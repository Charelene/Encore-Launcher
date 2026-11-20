//! The editor's music and sounds (MEDIA/*.xma, XMA2), from the avatar pack's sounds/ (16-bit WAV at their own rate, decoded when the
//! pack was built), made stereo at the output device's rate when the editor opens, and mixed through cpal: one music voice and any
//! number of effects.

use crate::pack::{self, Files};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::HashMap;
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

    /// The next frames into `out`: written over it, or added to what is there (`add`: a host's mixer has its own sounds in it).
    fn fill(&mut self, out: &mut [f32], channels: usize, add: bool) {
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
                let v = acc[c.min(1)] + if add { *o } else { 0.0 };
                *o = v.clamp(-1.0, 1.0);
            }
        }
    }
}

/// The editor's mixer, as a host's output callback adds it in (Audio::feed).
#[derive(Clone)]
pub struct Feed(Arc<Mutex<Mixer>>);

impl Feed {
    /// Adds the next frames of the editor's music and sounds to `out` (interleaved, `channels` per frame, the rate the editor was
    /// made for).
    pub fn add(&self, out: &mut [f32], channels: usize) {
        if let Ok(mut m) = self.0.lock() {
            m.fill(out, channels.max(1), true);
        }
    }
}

pub struct Audio {
    mixer: Arc<Mutex<Mixer>>,
    sounds: Arc<Mutex<HashMap<String, Arc<Vec<f32>>>>>,
    rate: u32,
    _stream: Option<cpal::Stream>,
    /// The thread making the pack's sounds ready, stopped between two sounds and joined when the editor closes.
    stop: Arc<std::sync::atomic::AtomicBool>,
    loader: Option<std::thread::JoinHandle<()>>,
}

/// A 16-bit PCM WAV file: its channels, its rate and its samples as f32, interleaved.
fn read_wav(b: &[u8]) -> Option<(usize, u32, Vec<f32>)> {
    if b.get(..4)? != b"RIFF" || b.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut format = None;
    let mut o = 12;
    while o + 8 <= b.len() {
        let id = &b[o..o + 4];
        let len = u32::from_le_bytes([b[o + 4], b[o + 5], b[o + 6], b[o + 7]]) as usize;
        if id == b"fmt " {
            let f = b.get(o + 8..o + 8 + 16)?;
            let (tag, channels, rate, bits) = (
                u16::from_le_bytes([f[0], f[1]]),
                u16::from_le_bytes([f[2], f[3]]),
                u32::from_le_bytes([f[4], f[5], f[6], f[7]]),
                u16::from_le_bytes([f[14], f[15]]),
            );
            if tag != 1 || bits != 16 || channels == 0 || rate == 0 {
                return None;
            }
            format = Some((channels as usize, rate));
        }
        if id == b"data" {
            let (channels, rate) = format?;
            let d = b.get(o + 8..(o + 8 + len).min(b.len()))?;
            let pcm = d
                .as_chunks::<2>()
                .0
                .iter()
                .map(|s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0)
                .collect();
            return Some((channels, rate, pcm));
        }
        o += 8 + len + (len & 1);
    }
    None
}

/// Interleaved samples made stereo at `rate`: mono to both sides, more than two channels down to the first two, the rate changed by
/// linear interpolation between neighbouring frames.
fn stereo_at(channels: usize, from: u32, pcm: &[f32], rate: u32) -> Vec<f32> {
    let frames = pcm.len() / channels;
    if frames == 0 {
        return Vec::new();
    }
    let at = |f: usize, side: usize| pcm[f.min(frames - 1) * channels + side.min(channels - 1)];
    let step = from as f64 / rate as f64;
    let n = ((frames as f64) / step).floor() as usize;
    let mut out = Vec::with_capacity(n * 2);
    for i in 0..n {
        let t = i as f64 * step;
        let (f, k) = (t as usize, (t - t.floor()) as f32);
        for side in 0..2 {
            let (a, b) = (at(f, side), at(f + 1, side));
            out.push(a + (b - a) * k);
        }
    }
    out
}

impl Audio {
    /// Mixed by a host into its own output at `rate` (the launcher's sound.rs), through `feed`: no stream of its own.
    pub fn hosted(files: Arc<dyn Files>, rate: u32) -> Audio {
        Audio::start(files, Arc::default(), rate.max(1), None)
    }

    /// What a host adds to its output: the editor's music and sounds, from its own output callback.
    pub fn feed(&self) -> Feed {
        Feed(self.mixer.clone())
    }

    /// Opens the default output and makes the pack's sounds ready for it in the background, short effects first.
    pub fn new(files: Arc<dyn Files>) -> Audio {
        let mixer: Arc<Mutex<Mixer>> = Arc::default();
        let mut rate = 48000;
        let mut stream = None;
        if let Some(dev) = cpal::default_host().default_output_device() {
            if let Ok(cfg) = dev.default_output_config() {
                rate = cfg.sample_rate().0;
                let channels = cfg.channels() as usize;
                let m = mixer.clone();
                let config: cpal::StreamConfig = cfg.clone().into();
                let s = match cfg.sample_format() {
                    cpal::SampleFormat::F32 => dev.build_output_stream(
                        &config,
                        move |out: &mut [f32], _| m.lock().unwrap().fill(out, channels, false),
                        |_| {},
                        None,
                    ),
                    _ => {
                        let mut buf = Vec::new();
                        dev.build_output_stream(
                            &config,
                            move |out: &mut [i16], _| {
                                buf.resize(out.len(), 0.0);
                                m.lock().unwrap().fill(&mut buf, channels, false);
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
        Audio::start(files, mixer, rate, stream)
    }

    /// The pack's sounds made ready for `rate` on a thread of their own, short effects first.
    fn start(files: Arc<dyn Files>, mixer: Arc<Mutex<Mixer>>, rate: u32, stream: Option<cpal::Stream>) -> Audio {
        let sounds: Arc<Mutex<HashMap<String, Arc<Vec<f32>>>>> = Arc::default();
        let snd = sounds.clone();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stopped = stop.clone();
        let loader = std::thread::spawn(move || {
            let mut wavs: Vec<(String, Vec<u8>)> = files
                .names()
                .into_iter()
                .filter_map(|n| {
                    let stem = n.strip_prefix(pack::SOUNDS)?.strip_suffix(".wav")?.to_string();
                    Some((stem, files.read(&n)?))
                })
                .collect();
            // Short effects first, music last.
            wavs.sort_by_key(|(_, b)| b.len());
            for (stem, b) in wavs {
                if stopped.load(std::sync::atomic::Ordering::Relaxed) {
                    return;
                }
                if let Some((channels, from, pcm)) = read_wav(&b) {
                    snd.lock()
                        .unwrap()
                        .insert(stem.to_lowercase(), Arc::new(stereo_at(channels, from, &pcm, rate)));
                }
            }
        });
        Audio {
            mixer,
            sounds,
            rate,
            _stream: stream,
            stop,
            loader: Some(loader),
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

impl Drop for Audio {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(l) = self.loader.take() {
            let _ = l.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mono_doubles_to_stereo() {
        let out = stereo_at(1, 22050, &[0.0, 0.5, 1.0, 0.5], 44100);
        assert_eq!(
            out,
            vec![0.0, 0.0, 0.25, 0.25, 0.5, 0.5, 0.75, 0.75, 1.0, 1.0, 0.75, 0.75, 0.5, 0.5, 0.5, 0.5]
        );
    }

    #[test]
    fn a_feed_adds_to_what_the_host_has() {
        let m: Arc<Mutex<Mixer>> = Arc::default();
        m.lock().unwrap().sfx.push(Voice {
            pcm: Arc::new(vec![0.25, -0.25, 0.25, -0.25]),
            pos: 0,
            gain: 1.0,
            fade: 0.0,
            looping: false,
        });
        let mut out = vec![0.5, 0.5, 0.5, 0.5, 0.5, 0.5];
        Feed(m).add(&mut out, 2);
        assert_eq!(&out[..2], &[0.75, 0.25], "the host's own sound stays under the editor's");
        assert_eq!(&out[4..], &[0.5, 0.5], "nothing added once the voice has ended");
    }

    #[test]
    fn wav_reads_its_format() {
        let mut b = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&[1, 0, 2, 0]);
        b.extend_from_slice(&22050u32.to_le_bytes());
        b.extend_from_slice(&(22050u32 * 4).to_le_bytes());
        b.extend_from_slice(&[4, 0, 16, 0]);
        b.extend_from_slice(b"data");
        b.extend_from_slice(&4u32.to_le_bytes());
        b.extend_from_slice(&16384i16.to_le_bytes());
        b.extend_from_slice(&(-16384i16).to_le_bytes());
        assert_eq!(read_wav(&b), Some((2, 22050, vec![0.5, -0.5])));
    }
}
