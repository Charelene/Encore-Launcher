//! The dash's sounds: the 360's own UI sounds from the asset pack, mixed on the default output device the way XB360_DASH's AudioEngine
//! mixes them (src/AudioEngine.cpp): each wav as it is, at its own rate and with no pitch (MA_SOUND_FLAG_NO_PITCH, :232-236, :345), at
//! unity gain, over whatever is already playing, up to 16 at once; a 17th is not started (:340-343) and nothing cuts a sound short. The
//! files sfx.rs names are read when the pack opens, so a first press does not wait on the disk (:229-231). A sound is named
//! `<source>/<name>`: `cue/` the dash bank's waves by cue name, `xam/`, `hud/` and `dash/` the loose files. Without a device or a pack the
//! dash is silent and says so once in the log.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use encore_core::x360::Pack;

struct Wav {
    channels: usize,
    rate: f32,
    data: Vec<f32>,
}

/// 16-bit PCM RIFF, as the pack's sounds are written.
fn wav(bytes: &[u8]) -> Option<Wav> {
    if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut p, mut fmt, mut data) = (12usize, None, None);
    while p + 8 <= bytes.len() {
        let id = &bytes[p..p + 4];
        let len = u32::from_le_bytes(bytes[p + 4..p + 8].try_into().ok()?) as usize;
        let body = bytes.get(p + 8..(p + 8 + len).min(bytes.len()))?;
        match id {
            b"fmt " => fmt = Some(body),
            b"data" => data = Some(body),
            _ => {}
        }
        p += 8 + len + (len & 1);
    }
    let fmt = fmt?;
    let tag = u16::from_le_bytes([fmt[0], fmt[1]]);
    let channels = u16::from_le_bytes([fmt[2], fmt[3]]) as usize;
    let rate = u32::from_le_bytes(fmt[4..8].try_into().ok()?) as f32;
    let bits = u16::from_le_bytes([fmt[14], fmt[15]]);
    if tag != 1 || bits != 16 || channels == 0 {
        return None;
    }
    let data = data?.as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c) as f32 / 32768.0).collect();
    Some(Wav { channels, rate, data })
}

struct Voice {
    wav: Arc<Wav>,
    pos: f64,
    step: f64,
}

pub struct Sounds {
    _stream: Option<cpal::Stream>,
    /// The stream reported an error (its device went away: ALSA's poll() returning POLLERR, over and over, under gamescope): it is
    /// dropped and opened again ([`Sounds::heal`]).
    broken: Arc<AtomicBool>,
    /// When the stream was last opened again: at most every [`REOPEN_EVERY`].
    reopened: Option<Instant>,
    voices: Arc<Mutex<Vec<Voice>>>,
    out_rate: f32,
    loaded: HashMap<String, Arc<Wav>>,
    pack: Option<Pack>,
    pub on: bool,
    dev: bool,
}

/// The Guide's achievement-toast sounds in Encore's cache (`ach/normal`, `ach/rare`, `ach/mythic`: ach-sound-<tier>.wav), fetched from the
/// FH2MP mirror by [`fetch_ach_sound`]: the Encore theme's toasts play the regular one, as the FH2MP Guide plays it for every toast in its
/// FH2MP and Xbox One styles (guide.cpp toast_sound).
pub fn ach_dir(dev: bool) -> std::path::PathBuf {
    encore_core::paths::cache_dir(dev).join("achievement-toast")
}

/// The regular achievement sound into [`ach_dir`] from the mirror, checked against its pin (encore-fh2 pins ACH_TOAST); kept while it
/// matches. On a thread of its own: a missing sound only leaves the toast silent until it is there.
pub fn fetch_ach_sound(dev: bool) {
    std::thread::spawn(move || {
        let name = "ach-sound-normal.wav";
        let Some((_, sha, size)) = encore_fh2::pins::ACH_TOAST.iter().find(|(n, _, _)| *n == name) else {
            return;
        };
        let e = encore_core::download::Entry {
            name: name.into(),
            sha256: (*sha).into(),
            size: *size,
        };
        let url = format!("{}{name}", encore_fh2::pins::ACH_TOAST_BASE);
        if let Err(err) = encore_core::download::fetch(&url, &e, &ach_dir(dev), &mut |_, _| {}, &|| false) {
            tracing::warn!(target: "sound", file = name, error = %err, effect = "the Encore theme's toasts are silent", "sound.ach_missing");
        }
    });
}

/// A screen's own mixer added to the dash's output: the avatar editor's music and sounds (avatar.rs). Kept here rather than on Sounds,
/// which is made again when the pack arrives.
static ADDED: Mutex<Option<encore_avatar::editor::audio::Feed>> = Mutex::new(None);

/// Adds `feed` to the dash's output from now on (None: no longer).
pub fn add(feed: Option<encore_avatar::editor::audio::Feed>) {
    *ADDED.lock().unwrap_or_else(|e| e.into_inner()) = feed;
}

/// The default output's rate, the one [`Sounds`] runs the dash's output at (48000 without a device): for a screen's own mixer made
/// before the dash's sound is (the avatar editor opened from the start, `--screen avatar-editor`). A mixer made for another rate plays
/// out of tune: sounds made for 48000 played at 44100 come out 8 % slow, a semitone and a half flat.
pub fn output_rate() -> u32 {
    cpal::default_host()
        .default_output_device()
        .and_then(|d| d.default_output_config().ok())
        .map(|c| c.sample_rate().0)
        .unwrap_or(48000)
}

/// XB360_DASH's kMaxVoices (AudioEngine.cpp:24-28).
const MAX_VOICES: usize = 16;

/// How often a broken stream is opened again.
const REOPEN_EVERY: Duration = Duration::from_secs(10);

impl Sounds {
    /// The output's rate (48000 without a device), which a screen's own mixer makes its sounds ready for ([`add`]).
    pub fn rate(&self) -> u32 {
        self.out_rate as u32
    }

    /// `dev`: the dev launcher's cache holds its [`ach_dir`].
    pub fn new(pack: Option<Pack>, on: bool, dev: bool) -> Sounds {
        let voices: Arc<Mutex<Vec<Voice>>> = Arc::new(Mutex::new(Vec::new()));
        let broken = Arc::new(AtomicBool::new(false));
        let (stream, out_rate) = match open(voices.clone(), broken.clone()) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!(target: "sound", error = %e, effect = "the dash is silent", "sound.no_device");
                (None, 48000.0)
            }
        };
        let mut s = Sounds {
            _stream: stream,
            broken,
            reopened: None,
            voices,
            out_rate,
            loaded: HashMap::new(),
            pack,
            on,
            dev,
        };
        if s.pack.is_some() {
            for name in crate::sfx::all().into_iter().chain(crate::hud::SOUNDS) {
                s.load(name);
            }
        }
        s
    }

    /// `name` from the pack, read once; a file that is not there stays silent (logged once). `ach/<tier>` is the Guide's achievement-toast
    /// sound from [`ach_dir`], read again until it is there (its download may still be on its way).
    fn load(&mut self, name: &str) -> Arc<Wav> {
        if let Some(w) = self.loaded.get(name) {
            return w.clone();
        }
        if let Some(tier) = name.strip_prefix("ach/") {
            let path = ach_dir(self.dev).join(format!("ach-sound-{tier}.wav"));
            return match std::fs::read(&path).ok().and_then(|b| wav(&b)) {
                Some(w) => {
                    let w = Arc::new(w);
                    self.loaded.insert(name.to_string(), w.clone());
                    w
                }
                None => Arc::new(Wav {
                    channels: 1,
                    rate: 1.0,
                    data: vec![],
                }),
            };
        }
        let w = match self
            .pack
            .as_ref()
            .and_then(|p| p.bytes(&format!("sounds/{name}.wav")))
            .and_then(|b| wav(&b))
        {
            Some(w) => Arc::new(w),
            None => {
                tracing::warn!(target: "sound", sound = name, "sound.missing");
                Arc::new(Wav {
                    channels: 1,
                    rate: 1.0,
                    data: vec![],
                })
            }
        };
        self.loaded.insert(name.to_string(), w.clone());
        w
    }

    /// A stream that reported an error is dropped at once (its thread would go on reporting it), and opened again at most every
    /// [`REOPEN_EVERY`]. Called each frame and before each sound.
    pub fn heal(&mut self) {
        if !self.broken.load(Ordering::Relaxed) {
            return;
        }
        self._stream = None;
        if self.reopened.is_some_and(|t| t.elapsed() < REOPEN_EVERY) {
            return;
        }
        self.reopened = Some(Instant::now());
        self.voices.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.broken.store(false, Ordering::Relaxed);
        match open(self.voices.clone(), self.broken.clone()) {
            Ok((stream, rate)) => {
                self._stream = stream;
                self.out_rate = rate;
                tracing::info!(target: "sound", "sound.reopened");
            }
            Err(e) => {
                self.broken.store(true, Ordering::Relaxed);
                tracing::warn!(target: "sound", error = %e, then = "tried again in 10 s", "sound.reopen_failed");
            }
        }
    }

    /// Starts `name` (`cue/slot_roll_on`, `xam/btn_Focus`, ...) over whatever is playing.
    pub fn play(&mut self, name: &str) {
        self.heal();
        if !self.on || self._stream.is_none() {
            return;
        }
        let w = self.load(name);
        if w.data.is_empty() {
            return;
        }
        let step = (w.rate / self.out_rate) as f64;
        let mut v = self.voices.lock().unwrap_or_else(|e| e.into_inner());
        if v.len() >= MAX_VOICES {
            return;
        }
        v.push(Voice { wav: w, pos: 0.0, step });
    }
}

fn open(voices: Arc<Mutex<Vec<Voice>>>, broken: Arc<AtomicBool>) -> Result<(Option<cpal::Stream>, f32), String> {
    let dev = cpal::default_host().default_output_device().ok_or("no output device")?;
    let cfg = dev.default_output_config().map_err(|e| e.to_string())?;
    let fmt = cfg.sample_format();
    let config: cpal::StreamConfig = cfg.into();
    let channels = config.channels as usize;
    let rate = config.sample_rate.0 as f32;
    tracing::info!(target: "sound", rate = config.sample_rate.0, channels, "sound.output");
    // the first error of this stream only: a lost device repeats it thousands of times a second (2026-11-20, gamescope: the log held
    // nothing else); the dash drops the stream on its next frame (Sounds::heal)
    let err = move |e: cpal::StreamError| {
        if !broken.swap(true, Ordering::Relaxed) {
            tracing::warn!(target: "sound", error = %e, effect = "the stream is closed and opened again", "sound.stream_error");
        }
    };
    // every voice summed into `acc` (interleaved, `channels` wide); a voice with fewer channels repeats its last one
    let mix = move |acc: &mut [f32]| {
        acc.fill(0.0);
        let mut v = voices.lock().unwrap_or_else(|e| e.into_inner());
        for voice in v.iter_mut() {
            let wc = voice.wav.channels;
            let n = voice.wav.data.len() / wc;
            for frame in acc.chunks_exact_mut(channels) {
                let i = voice.pos as usize;
                if i + 1 >= n {
                    break;
                }
                let frac = (voice.pos - i as f64) as f32;
                for (c, out) in frame.iter_mut().enumerate() {
                    let k = c.min(wc - 1);
                    let (a, b) = (voice.wav.data[i * wc + k], voice.wav.data[(i + 1) * wc + k]);
                    *out += a + (b - a) * frac;
                }
                voice.pos += voice.step;
            }
        }
        v.retain(|voice| (voice.pos as usize) + 1 < voice.wav.data.len() / voice.wav.channels);
        drop(v);
        if let Some(feed) = ADDED.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            feed.add(acc, channels);
        }
    };
    let stream = match fmt {
        cpal::SampleFormat::F32 => dev.build_output_stream(
            &config,
            move |data: &mut [f32], _| {
                mix(data);
                for s in data.iter_mut() {
                    *s = s.clamp(-1.0, 1.0);
                }
            },
            err,
            None,
        ),
        cpal::SampleFormat::I16 => {
            let mut acc: Vec<f32> = Vec::new();
            dev.build_output_stream(
                &config,
                move |data: &mut [i16], _| {
                    acc.resize(data.len(), 0.0);
                    mix(&mut acc);
                    for (d, s) in data.iter_mut().zip(&acc) {
                        *d = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
                    }
                },
                err,
                None,
            )
        }
        other => return Err(format!("output format {other:?}")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((Some(stream), rate))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pcm_wav_reads() {
        let mut b = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&[1, 0, 1, 0]);
        b.extend_from_slice(&44100u32.to_le_bytes());
        b.extend_from_slice(&88200u32.to_le_bytes());
        b.extend_from_slice(&[2, 0, 16, 0]);
        b.extend_from_slice(b"data");
        b.extend_from_slice(&4u32.to_le_bytes());
        b.extend_from_slice(&[0, 0x40, 0, 0xC0]);
        let w = wav(&b).unwrap();
        assert_eq!((w.channels, w.rate), (1, 44100.0));
        assert_eq!(w.data, vec![0.5, -0.5]);
    }

    #[test]
    fn every_mapped_file_reads_from_the_pack() {
        let Some(dir) = encore_core::prereq::data(
            "sound::every_mapped_file_reads_from_the_pack",
            "ENCORE_X360_DIR",
            "the 360 asset pack folder",
        ) else {
            return;
        };
        let pack = Pack::open(std::path::Path::new(&dir), false).expect("ENCORE_X360_DIR opens");
        for name in crate::sfx::all() {
            let b = pack
                .bytes(&format!("sounds/{name}.wav"))
                .unwrap_or_else(|| panic!("{name} is not in the pack's manifest"));
            assert!(wav(&b).is_some_and(|w| !w.data.is_empty()), "{name} does not read as 16-bit PCM");
        }
    }
}
