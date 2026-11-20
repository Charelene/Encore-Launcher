//! The editor's music and sounds (MEDIA/*.xma, XMA2), decoded once with ffmpeg into 16-bit stereo WAV files at
//! the output device's rate (a cache folder), and mixed through cpal: one music voice and any number of effects.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

struct Voice {
    pcm: Arc<Vec<f32>>,
    pos: usize,
    gain: f32,
    /// Per-sample gain change (fades); the voice ends when the gain reaches zero going down.
    fade: f32,
    looping: bool,
}

#[derive(Default)]
struct Mixer {
    music: Option<Voice>,
    old_music: Option<Voice>,
    sfx: Vec<Voice>,
    music_ended: bool,
}

impl Mixer {
    fn next(v: &mut Voice) -> Option<[f32; 2]> {
        if v.pos + 1 >= v.pcm.len() {
            if !v.looping || v.pcm.len() < 2 {
                return None;
            }
            v.pos = 0;
        }
        let s = [v.pcm[v.pos] * v.gain, v.pcm[v.pos + 1] * v.gain];
        v.pos += 2;
        v.gain += v.fade;
        if v.gain > 1.0 {
            v.gain = 1.0;
            v.fade = 0.0;
        }
        if v.gain <= 0.0 && v.fade < 0.0 {
            return None;
        }
        Some(s)
    }

    fn fill(&mut self, out: &mut [f32], channels: usize) {
        for frame in out.chunks_mut(channels) {
            let mut acc = [0f32; 2];
            if let Some(v) = &mut self.music {
                match Self::next(v) {
                    Some(s) => {
                        acc[0] += s[0] * 0.8;
                        acc[1] += s[1] * 0.8;
                    }
                    None => {
                        self.music = None;
                        self.music_ended = true;
                    }
                }
            }
            if let Some(v) = &mut self.old_music {
                match Self::next(v) {
                    Some(s) => {
                        acc[0] += s[0] * 0.8;
                        acc[1] += s[1] * 0.8;
                    }
                    None => self.old_music = None,
                }
            }
            self.sfx.retain_mut(|v| match Self::next(v) {
                Some(s) => {
                    acc[0] += s[0];
                    acc[1] += s[1];
                    true
                }
                None => false,
            });
            for (c, o) in frame.iter_mut().enumerate() {
                *o = acc[c.min(1)].clamp(-1.0, 1.0);
            }
        }
    }
}

pub struct Audio {
    mixer: Arc<Mutex<Mixer>>,
    sounds: Arc<Mutex<HashMap<String, Arc<Vec<f32>>>>>,
    rate: u32,
    _stream: Option<cpal::Stream>,
}

/// A 16-bit PCM WAV file's samples as f32.
fn read_wav(p: &Path) -> Option<Vec<f32>> {
    let b = std::fs::read(p).ok()?;
    if b.get(..4)? != b"RIFF" || b.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut o = 12;
    while o + 8 <= b.len() {
        let id = &b[o..o + 4];
        let len = u32::from_le_bytes([b[o + 4], b[o + 5], b[o + 6], b[o + 7]]) as usize;
        if id == b"data" {
            let d = b.get(o + 8..(o + 8 + len).min(b.len()))?;
            return Some(
                d.as_chunks::<2>()
                    .0
                    .iter()
                    .map(|s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0)
                    .collect(),
            );
        }
        o += 8 + len + (len & 1);
    }
    None
}

impl Audio {
    /// Opens the default output and starts decoding `media`'s XMA files into `cache` in the background (already
    /// decoded files load straight away).
    pub fn new(media: &Path, cache: &Path, ffmpeg: &Path) -> Audio {
        let mixer: Arc<Mutex<Mixer>> = Arc::default();
        let sounds: Arc<Mutex<HashMap<String, Arc<Vec<f32>>>>> = Arc::default();
        let mut rate = 48000;
        let mut stream = None;
        if let Some(dev) = cpal::default_host().default_output_device() {
            if let Ok(cfg) = dev.default_output_config() {
                rate = cfg.sample_rate().0;
                let channels = cfg.channels() as usize;
                let m = mixer.clone();
                let config: cpal::StreamConfig = cfg.clone().into();
                let s = match cfg.sample_format() {
                    cpal::SampleFormat::F32 => {
                        dev.build_output_stream(&config, move |out: &mut [f32], _| m.lock().unwrap().fill(out, channels), |_| {}, None)
                    }
                    _ => {
                        let mut buf = Vec::new();
                        dev.build_output_stream(
                            &config,
                            move |out: &mut [i16], _| {
                                buf.resize(out.len(), 0.0);
                                m.lock().unwrap().fill(&mut buf, channels);
                                for (o, v) in out.iter_mut().zip(&buf) {
                                    *o = (v * 32767.0) as i16;
                                }
                            },
                            |_| {},
                            None,
                        )
                    }
                };
                if let Ok(s) = s {
                    let _ = s.play();
                    stream = Some(s);
                }
            }
        }
        let (media, cache, ffmpeg, snd) = (media.to_path_buf(), cache.join(format!("{rate}")), ffmpeg.to_path_buf(), sounds.clone());
        std::thread::spawn(move || {
            let _ = std::fs::create_dir_all(&cache);
            let mut files: Vec<PathBuf> = std::fs::read_dir(&media)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.extension()
                        .and_then(|x| x.to_str())
                        .map(|x| x.eq_ignore_ascii_case("xma"))
                        .unwrap_or(false)
                })
                .collect();
            // Short effects first, music last.
            files.sort_by_key(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0));
            for f in files {
                let stem = f.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
                let wav = cache.join(format!("{stem}.wav"));
                if !wav.exists() {
                    let _ = std::process::Command::new(&ffmpeg)
                        .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
                        .arg(&f)
                        .args(["-ac", "2", "-ar", &rate.to_string(), "-c:a", "pcm_s16le"])
                        .arg(&wav)
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .status();
                }
                if let Some(pcm) = read_wav(&wav) {
                    snd.lock().unwrap().insert(stem.to_lowercase(), Arc::new(pcm));
                }
            }
        });
        Audio {
            mixer,
            sounds,
            rate,
            _stream: stream,
        }
    }

    fn get(&self, name: &str) -> Option<Arc<Vec<f32>>> {
        self.sounds.lock().unwrap().get(&name.to_lowercase()).cloned()
    }

    /// Plays an effect (file stem of the editor's XMA, e.g. "selecting_an_item").
    pub fn sfx(&self, name: &str) {
        if std::env::var_os("AVEDIT_LOG").is_some() {
            eprintln!("sfx {name} {}", if self.get(name).is_some() { "" } else { "(not loaded)" });
        }
        if let Some(pcm) = self.get(name) {
            let mut m = self.mixer.lock().unwrap();
            if m.sfx.len() < 24 {
                m.sfx.push(Voice {
                    pcm,
                    pos: 0,
                    gain: 1.0,
                    fade: 0.0,
                    looping: false,
                });
            }
        }
    }

    /// Switches the music, the old track fading out and the new one in over `secs`. False while the track is not
    /// decoded yet.
    pub fn music_fade(&self, name: &str, looping: bool, secs: f32) -> bool {
        let Some(pcm) = self.get(name) else { return false };
        let fade = 1.0 / (self.rate as f32 * secs.max(0.001));
        let mut m = self.mixer.lock().unwrap();
        if let Some(mut old) = m.music.take() {
            old.fade = -fade;
            m.old_music = Some(old);
        }
        m.music = Some(Voice {
            pcm,
            pos: 0,
            gain: 0.0,
            fade,
            looping,
        });
        m.music_ended = false;
        true
    }

    /// The music fading out to nothing over `secs` (the director's state 4).
    pub fn silence(&self, secs: f32) {
        let fade = 1.0 / (self.rate as f32 * secs.max(0.001));
        let mut m = self.mixer.lock().unwrap();
        if let Some(mut old) = m.music.take() {
            old.fade = -fade;
            m.old_music = Some(old);
        }
        m.music_ended = false;
    }

    /// True once after a non-looping track has played out.
    pub fn music_ended(&self) -> bool {
        std::mem::take(&mut self.mixer.lock().unwrap().music_ended)
    }
}
