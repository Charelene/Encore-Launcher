//! The dash's sounds: the 360's own UI sounds from the asset pack, mixed on the default output device the way XB360_DASH's AudioEngine
//! mixes them (src/AudioEngine.cpp): each wav as it is, at its own rate and with no pitch (MA_SOUND_FLAG_NO_PITCH, :232-236, :345), at
//! unity gain, over whatever is already playing, up to 16 at once; a 17th is not started (:340-343) and nothing cuts a sound short. The
//! files sfx.rs names are read when the pack opens, so a first press does not wait on the disk (:229-231). A sound is named
//! `<source>/<name>`: `cue/` the dash bank's waves by cue name, `xam/`, `hud/` and `dash/` the loose files. Without a device or a pack the
//! dash is silent and says so once in the log.
//!
//! The player's own notification sound ([`OWN_NOTIFY`] in [`own_dir`]) plays for every notification the dash shows and every regular
//! achievement, in place of the pack's `xam/NotifyPopup` and of the downloaded `ach/normal`; see [`own_dir`] for where it goes.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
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

/// A RIFF WAVE as the mixer takes it (samples as f32, interleaved). The pack's sounds are 16-bit PCM; the player's own file may be what
/// their editor wrote, so these read: PCM of 8 (unsigned), 16, 24 and 32 bits and 32-bit IEEE float, in a plain `fmt ` chunk or a
/// WAVE_FORMAT_EXTENSIBLE one; any number of channels (a mono sound is heard in both ears; channels the output lacks are not played);
/// any rate from 1 to 768 kHz (the mixer resamples to the output's); chunks in any order (a LIST before the samples); a `data` chunk that
/// claims more than the file holds (the samples there play). None, so silent: compressed WAVs (ADPCM, A-law, mu-law, MP3 in a WAV),
/// 64-bit float, a header that is short or damaged, a file with no `fmt ` or no `data`. Never a panic, whatever the bytes.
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
    let fmt = fmt.filter(|f| f.len() >= 16)?;
    let mut tag = u16::from_le_bytes([fmt[0], fmt[1]]);
    let channels = u16::from_le_bytes([fmt[2], fmt[3]]) as usize;
    let rate = u32::from_le_bytes(fmt[4..8].try_into().ok()?);
    let bits = u16::from_le_bytes([fmt[14], fmt[15]]);
    // WAVE_FORMAT_EXTENSIBLE: the format is the first two bytes of the sub-format's GUID, after the 16 bytes, cbSize, the valid bits and the
    // channel mask
    if tag == 0xFFFE {
        tag = u16::from_le_bytes([*fmt.get(24)?, *fmt.get(25)?]);
    }
    // a rate of 0 would be a voice that never ends
    if channels == 0 || !(1_000..=768_000).contains(&rate) {
        return None;
    }
    let data = data?;
    let data: Vec<f32> = match (tag, bits) {
        (1, 8) => data.iter().map(|&b| (f32::from(b) - 128.0) / 128.0).collect(),
        (1, 16) => data.as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c) as f32 / 32768.0).collect(),
        (1, 24) => data
            .as_chunks::<3>()
            .0
            .iter()
            .map(|c| (i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8) as f32 / 8_388_608.0)
            .collect(),
        (1, 32) => data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| i32::from_le_bytes(*c) as f32 / 2_147_483_648.0)
            .collect(),
        // a NaN or infinite sample would go to the device as it is
        (3, 32) => data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .map(|v| if v.is_finite() { v } else { 0.0 })
            .collect(),
        _ => return None,
    };
    Some(Wav {
        channels,
        rate: rate as f32,
        data,
    })
}

/// The player's own sounds: `<config dir>/sounds/` (the dev launcher's: `%APPDATA%\Encore-Dev\sounds`). Nothing console-made ships with
/// Encore, so the Xbox One-style dash keeps the console's own sounds in `<config dir>/xb1-sounds/` (sounds.rs) for the player to put there;
/// the notification sound is kept the same way, in a folder of its own because it is the 360 and Encore dashes' and the Guide's, which
/// that dash is not.
pub fn own_dir(dev: bool) -> PathBuf {
    encore_core::paths::config_dir(dev).join("sounds")
}

/// The player's notification sound, `NotifyPopup_stereo.wav` in [`own_dir`]: a stereo NotifyPopup (the file the user gave on 2026-12-01 is
/// 16-bit PCM, 48 kHz, 1.5 s; [`wav`] says what else reads). It is a console-style asset, the player's own file: it is never in this
/// repository (not under assets/, not embedded, not a test's fixture). It plays as every notification the dash shows (toast.rs) and every
/// regular achievement ([`NOTIFY`]), and wins over the pack's NotifyPopup and over the download ([`ach_dir`]). Absent or unreadable, the
/// dash plays what it did before: those, or nothing.
pub const OWN_NOTIFY: &str = "NotifyPopup_stereo.wav";

/// The sounds [`OWN_NOTIFY`] stands for. `xam/NotifyPopup` is the notification of the Xbox 360 theme (toast.rs); `ach/normal` is the
/// notification of the Encore theme (toast.rs) and the tone of the Guide's toasts in the dash, a message, an invite, a friend online or an
/// achievement of the regular tier (dash/guide.rs: Tone::Toast). The rare and mythic tiers keep their own files.
const NOTIFY: [&str; 2] = ["xam/NotifyPopup", "ach/normal"];

/// The biggest own sound read: a notification is a second or two; 16 MiB is three minutes of 48 kHz stereo 16-bit (the Guide's own limit
/// for its sounds, overlay.cpp read_file).
const OWN_MAX: u64 = 16 << 20;

/// What [`OWN_NOTIFY`] is in a folder.
enum Own {
    /// Not there: the usual case, said nowhere.
    Absent,
    /// There, but not a sound this reads (why).
    Unreadable(String),
    Ready(Wav),
}

/// [`OWN_NOTIFY`] in `dir`, read.
fn own_notify(dir: &Path) -> Own {
    own_notify_within(dir, OWN_MAX)
}

/// [`own_notify`] with a file of at most `max` bytes.
fn own_notify_within(dir: &Path, max: u64) -> Own {
    let file = match std::fs::File::open(dir.join(OWN_NOTIFY)) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Own::Absent,
        Err(e) => return Own::Unreadable(e.to_string()),
    };
    // one byte more than the limit is enough to know the file is over it
    let mut bytes = Vec::new();
    if let Err(e) = file.take(max + 1).read_to_end(&mut bytes) {
        return Own::Unreadable(e.to_string());
    }
    if bytes.len() as u64 > max {
        return Own::Unreadable(format!("bigger than {max} bytes"));
    }
    match wav(&bytes) {
        Some(w) if !w.data.is_empty() => Own::Ready(w),
        _ => Own::Unreadable("not a WAV file this reads, or with no samples in it".into()),
    }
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
    /// Where the player's notification sound is looked for ([`own_dir`]) and where the downloaded achievement sounds are ([`ach_dir`]).
    own: PathBuf,
    ach: PathBuf,
    /// The player's notification sound, once it was read ([`Sounds::own_sound`]).
    own_wav: Option<Arc<Wav>>,
    /// The player's notification sound did not read, and the log said so (once, not at every toast).
    told: bool,
}

/// The Guide's achievement-toast sounds in Encore's cache (`ach/normal`, `ach/rare`, `ach/mythic`: ach-sound-<tier>.wav), fetched from the
/// FH2MP mirror by [`fetch_ach_sound`]: the Encore theme's toasts play the regular one, as the FH2MP Guide plays it for every toast in its
/// FH2MP and Xbox One styles (guide.cpp toast_sound). The player's own sound ([`OWN_NOTIFY`]) wins over the regular one.
pub fn ach_dir(dev: bool) -> PathBuf {
    encore_core::paths::cache_dir(dev).join("achievement-toast")
}

/// Whether the regular achievement sound is to be fetched: not while the player's own notification sound reads in `own`, which wins over
/// it (and the log would say the toasts were silent when they were not).
fn ach_fetch_wanted(own: &Path) -> bool {
    !matches!(own_notify(own), Own::Ready(_))
}

/// The regular achievement sound into [`ach_dir`] from the mirror, checked against its pin (encore-fh2 pins ACH_TOAST); kept while it
/// matches. On a thread of its own: a missing sound only leaves the toast silent until it is there. Not at all when the player has their
/// own ([`OWN_NOTIFY`]).
pub fn fetch_ach_sound(dev: bool) {
    std::thread::spawn(move || {
        if !ach_fetch_wanted(&own_dir(dev)) {
            return;
        }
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

    /// `dev`: the dev launcher's own folders hold its [`own_dir`] and its [`ach_dir`].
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
            own: own_dir(dev),
            ach: ach_dir(dev),
            own_wav: None,
            told: false,
        };
        if s.pack.is_some() {
            for name in crate::sfx::all().into_iter().chain(crate::hud::SOUNDS) {
                s.load(name);
            }
        }
        s
    }

    /// A mixer with no output device, reading from `own` and `ach` (tests: what would play, without a sound card).
    #[cfg(test)]
    fn quiet(pack: Option<Pack>, own: PathBuf, ach: PathBuf) -> Sounds {
        Sounds {
            _stream: None,
            broken: Arc::new(AtomicBool::new(false)),
            reopened: None,
            voices: Arc::new(Mutex::new(Vec::new())),
            out_rate: 48000.0,
            loaded: HashMap::new(),
            pack,
            on: true,
            own,
            ach,
            own_wav: None,
            told: false,
        }
    }

    /// The player's own notification sound ([`OWN_NOTIFY`]), read once it is there: a file put in [`own_dir`] while the dash runs plays from
    /// the next notification on. None where it is not (looked for at every notification: one failed open) or does not read (said once).
    fn own_sound(&mut self) -> Option<Arc<Wav>> {
        if let Some(w) = &self.own_wav {
            return Some(w.clone());
        }
        match own_notify(&self.own) {
            Own::Ready(w) => {
                tracing::info!(target: "sound", file = %self.own.join(OWN_NOTIFY).display(), "sound.own");
                self.own_wav = Some(Arc::new(w));
                self.own_wav.clone()
            }
            Own::Unreadable(why) => {
                if !self.told {
                    self.told = true;
                    tracing::warn!(
                        target: "sound",
                        file = %self.own.join(OWN_NOTIFY).display(),
                        error = %why,
                        effect = "the notification sound is the pack's or the download's, or none",
                        "sound.own_unreadable"
                    );
                }
                None
            }
            Own::Absent => None,
        }
    }

    /// `name` from the pack, read once; a file that is not there stays silent (logged once). `ach/<tier>` is the Guide's achievement-toast
    /// sound from [`ach_dir`], read again until it is there (its download may still be on its way). The player's own notification sound
    /// ([`OWN_NOTIFY`]) is what [`NOTIFY`] names play when it reads, before either.
    fn load(&mut self, name: &str) -> Arc<Wav> {
        if NOTIFY.contains(&name)
            && let Some(w) = self.own_sound()
        {
            return w;
        }
        if let Some(w) = self.loaded.get(name) {
            return w.clone();
        }
        if let Some(tier) = name.strip_prefix("ach/") {
            let path = self.ach.join(format!("ach-sound-{tier}.wav"));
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

    // --- the player's own notification sound: every WAV here is made in memory, nothing of the console's is a fixture ---

    /// A WAV file: a `fmt ` chunk of `tag`, `channels`, `rate` and `bits` (`extra` after its 16 bytes), a LIST chunk of odd length that the
    /// reader must step over (its pad byte too), then `data`.
    fn wav_file(tag: u16, channels: u16, rate: u32, bits: u16, extra: &[u8], data: &[u8]) -> Vec<u8> {
        let block = channels * bits / 8;
        let mut fmt = Vec::new();
        fmt.extend_from_slice(&tag.to_le_bytes());
        fmt.extend_from_slice(&channels.to_le_bytes());
        fmt.extend_from_slice(&rate.to_le_bytes());
        fmt.extend_from_slice(&(rate * u32::from(block)).to_le_bytes());
        fmt.extend_from_slice(&block.to_le_bytes());
        fmt.extend_from_slice(&bits.to_le_bytes());
        fmt.extend_from_slice(extra);
        let mut body = b"WAVEfmt ".to_vec();
        body.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
        body.extend_from_slice(&fmt);
        body.extend_from_slice(b"LIST");
        body.extend_from_slice(&3u32.to_le_bytes());
        body.extend_from_slice(b"abc\0");
        body.extend_from_slice(b"data");
        body.extend_from_slice(&(data.len() as u32).to_le_bytes());
        body.extend_from_slice(data);
        let mut file = b"RIFF".to_vec();
        file.extend_from_slice(&(body.len() as u32).to_le_bytes());
        file.extend_from_slice(&body);
        file
    }

    /// The header an extensible `fmt ` chunk carries after its 16 bytes: cbSize 22, the valid bits, the channel mask, then the sub-format's
    /// GUID, whose first two bytes are the real format.
    fn extensible(real: u16, bits: u16) -> Vec<u8> {
        let mut e = 22u16.to_le_bytes().to_vec();
        e.extend_from_slice(&bits.to_le_bytes());
        e.extend_from_slice(&3u32.to_le_bytes());
        e.extend_from_slice(&real.to_le_bytes());
        e.extend_from_slice(&[0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xAA, 0, 0x38, 0x9B, 0x71]);
        e
    }

    /// 16-bit stereo frames as the bytes of a `data` chunk.
    fn stereo16(frames: &[(i16, i16)]) -> Vec<u8> {
        frames
            .iter()
            .flat_map(|(l, r)| l.to_le_bytes().into_iter().chain(r.to_le_bytes()))
            .collect()
    }

    /// A folder of its own for a test, empty.
    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("encore-sound-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// What the user gave on 2026-12-01 is 16-bit PCM stereo at 48 kHz: it reads with its two channels apart, past a LIST chunk.
    #[test]
    fn a_stereo_16_bit_wav_reads_with_its_channels_apart() {
        let file = wav_file(1, 2, 48_000, 16, &[], &stereo16(&[(16384, -16384), (0, 32767), (-32768, 8192)]));
        let w = wav(&file).expect("16-bit PCM stereo reads");
        assert_eq!((w.channels, w.rate), (2, 48_000.0));
        assert_eq!(w.data, vec![0.5, -0.5, 0.0, 32767.0 / 32768.0, -1.0, 0.25]);
    }

    #[test]
    fn the_other_pcm_depths_and_float_read_as_the_same_loudness() {
        // half scale, in each: 8-bit is unsigned about 128, 24 and 32 bits are signed, float is itself
        let eight = wav_file(1, 1, 44_100, 8, &[], &[128, 192, 64, 0]);
        assert_eq!(wav(&eight).unwrap().data, vec![0.0, 0.5, -0.5, -1.0]);
        let twenty_four = wav_file(1, 2, 48_000, 24, &[], &[0, 0, 0x40, 0, 0, 0xC0]);
        let w = wav(&twenty_four).unwrap();
        assert_eq!((w.channels, w.data), (2, vec![0.5, -0.5]));
        let thirty_two = wav_file(1, 1, 48_000, 32, &[], &[0, 0, 0, 0x40, 0, 0, 0, 0xC0]);
        assert_eq!(wav(&thirty_two).unwrap().data, vec![0.5, -0.5]);
        let float: Vec<u8> = [0.5f32, -0.25, f32::NAN, f32::INFINITY].iter().flat_map(|v| v.to_le_bytes()).collect();
        assert_eq!(
            wav(&wav_file(3, 1, 48_000, 32, &[], &float)).unwrap().data,
            vec![0.5, -0.25, 0.0, 0.0],
            "a NaN or infinite sample is silence, not noise"
        );
        // an extensible header names the real format in its sub-format
        let ext = wav_file(0xFFFE, 2, 48_000, 16, &extensible(1, 16), &stereo16(&[(16384, -16384)]));
        assert_eq!(wav(&ext).unwrap().data, vec![0.5, -0.5]);
        let ext_float = wav_file(0xFFFE, 1, 48_000, 32, &extensible(3, 32), &0.5f32.to_le_bytes());
        assert_eq!(wav(&ext_float).unwrap().data, vec![0.5]);
    }

    #[test]
    fn a_wav_that_is_cut_short_plays_what_is_there_and_a_damaged_one_is_none_without_a_panic() {
        // a data chunk that claims more than the file holds (a recorder that stopped, a streamed file with the length unset)
        let mut cut = wav_file(1, 2, 48_000, 16, &[], &stereo16(&[(16384, -16384), (0, 32767)]));
        let at = cut.len() - 8 - 4;
        cut[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(wav(&cut).unwrap().data.len(), 4, "both frames play");
        // what is not a sound this reads
        let samples = stereo16(&[(1, 2)]);
        for (what, file) in [
            ("nothing", Vec::new()),
            ("RIFF and no more", b"RIFF".to_vec()),
            ("not a WAVE", b"RIFF\0\0\0\0AVI LIST".to_vec()),
            ("ADPCM", wav_file(2, 2, 48_000, 16, &[], &samples)),
            ("A-law", wav_file(6, 2, 48_000, 8, &[], &samples)),
            ("64-bit float", wav_file(3, 1, 48_000, 64, &[], &[0; 8])),
            ("no channels", wav_file(1, 0, 48_000, 16, &[], &samples)),
            ("a rate of 0, a voice that never ends", wav_file(1, 2, 0, 16, &[], &samples)),
            ("an extensible header with no sub-format", wav_file(0xFFFE, 2, 48_000, 16, &[], &samples)),
        ] {
            assert!(wav(&file).is_none(), "{what}");
        }
        // a fmt chunk shorter than 16 bytes used to be indexed past its end
        let mut short = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        short.extend_from_slice(&8u32.to_le_bytes());
        short.extend_from_slice(&[1, 0, 2, 0, 0x80, 0xBB, 0, 0]);
        assert!(wav(&short).is_none());
        // no data chunk, no fmt chunk
        let no_data = wav_file(1, 2, 48_000, 16, &[], &samples);
        assert!(wav(&no_data[..no_data.len() - 12]).is_none(), "the data chunk is cut off whole");
    }

    #[test]
    fn the_players_notification_file_is_read_where_it_is_and_nothing_is_said_where_it_is_not() {
        let dir = folder("own");
        assert!(matches!(own_notify(&dir), Own::Absent), "no file: the usual case");
        let file = wav_file(1, 2, 48_000, 16, &[], &stereo16(&[(16384, -16384); 100]));
        std::fs::write(dir.join(OWN_NOTIFY), &file).unwrap();
        let Own::Ready(w) = own_notify(&dir) else {
            panic!("a stereo 16-bit PCM file reads")
        };
        assert_eq!((w.channels, w.rate, w.data.len()), (2, 48_000.0, 200));
        // not a sound, a header with no samples, and a file over the limit: unreadable, never ready
        std::fs::write(dir.join(OWN_NOTIFY), b"this is not a WAV file").unwrap();
        assert!(matches!(own_notify(&dir), Own::Unreadable(_)));
        std::fs::write(dir.join(OWN_NOTIFY), wav_file(1, 2, 48_000, 16, &[], &[])).unwrap();
        assert!(matches!(own_notify(&dir), Own::Unreadable(_)), "no samples");
        std::fs::write(dir.join(OWN_NOTIFY), &file).unwrap();
        assert!(matches!(own_notify_within(&dir, file.len() as u64), Own::Ready(_)), "exactly the limit");
        assert!(matches!(own_notify_within(&dir, file.len() as u64 - 1), Own::Unreadable(_)), "one over");
        // a folder where the file should be is not a sound
        std::fs::remove_file(dir.join(OWN_NOTIFY)).unwrap();
        std::fs::create_dir(dir.join(OWN_NOTIFY)).unwrap();
        assert!(!matches!(own_notify(&dir), Own::Ready(_)));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The user (2026-12-01): "add NotifyPopup_stereo.wav as regular achievement and notification sound. in dash i hear exactly nothing."
    /// The Encore theme's toast played only a download the mirror did not have (404), so it was silent. The player's file is what both the
    /// notification of either theme and the regular achievement play, over the download and over the pack's own; the other tiers and the
    /// other sounds are as they were; with nothing there it is silent as before.
    #[test]
    fn the_players_notification_sound_plays_for_a_notification_and_a_regular_achievement_over_the_download_and_the_pack() {
        let (own, ach, packed) = (folder("play-own"), folder("play-ach"), folder("play-pack"));
        let mono = |rate| wav_file(1, 1, rate, 16, &[], &[0, 0x20, 0, 0x20]);
        std::fs::write(own.join(OWN_NOTIFY), wav_file(1, 2, 48_000, 16, &[], &stereo16(&[(1000, -1000); 4]))).unwrap();
        // what the dash had before: the download (normal and rare) and the pack's NotifyPopup and another sound
        std::fs::write(ach.join("ach-sound-normal.wav"), mono(44_100)).unwrap();
        std::fs::write(ach.join("ach-sound-rare.wav"), mono(22_050)).unwrap();
        std::fs::create_dir_all(packed.join("sounds/xam")).unwrap();
        for f in ["NotifyPopup", "btn_Focus"] {
            std::fs::write(packed.join(format!("sounds/xam/{f}.wav")), mono(44_100)).unwrap();
        }
        let pack = || Pack {
            dir: packed.clone(),
            files: ["xam/NotifyPopup", "xam/btn_Focus"]
                .iter()
                .map(|f| (format!("sounds/{f}.wav"), (0, String::new())))
                .collect(),
        };
        let shape = |s: &mut Sounds, name: &str| {
            let w = s.load(name);
            (w.channels, w.rate, w.data.len())
        };

        let mut s = Sounds::quiet(Some(pack()), own.clone(), ach.clone());
        assert_eq!(
            shape(&mut s, "ach/normal"),
            (2, 48_000.0, 8),
            "the Encore theme's toast, and the Guide's: the player's, not the download"
        );
        assert_eq!(
            shape(&mut s, "xam/NotifyPopup"),
            (2, 48_000.0, 8),
            "the Xbox 360 theme's toast: the player's, not the pack's"
        );
        assert_eq!(shape(&mut s, "ach/rare"), (1, 22_050.0, 2), "the rare tier keeps its own file");
        assert_eq!(shape(&mut s, "xam/btn_Focus"), (1, 44_100.0, 2), "every other sound is the pack's");
        assert_eq!(shape(&mut s, "ach/mythic"), (1, 1.0, 0), "no file for a tier: silent");

        // without the player's file, what it was: the download, the pack's
        std::fs::remove_file(own.join(OWN_NOTIFY)).unwrap();
        let mut s = Sounds::quiet(Some(pack()), own.clone(), ach.clone());
        assert_eq!(shape(&mut s, "ach/normal"), (1, 44_100.0, 2));
        assert_eq!(shape(&mut s, "xam/NotifyPopup"), (1, 44_100.0, 2));
        assert!(!s.told, "an absent file is not said");

        // a file that is not a sound is said once and the sounds are as without it
        std::fs::write(own.join(OWN_NOTIFY), b"not a sound").unwrap();
        let mut s = Sounds::quiet(Some(pack()), own.clone(), ach.clone());
        assert_eq!(shape(&mut s, "ach/normal"), (1, 44_100.0, 2));
        assert!(s.told, "said");
        assert_eq!(shape(&mut s, "xam/NotifyPopup"), (1, 44_100.0, 2));

        // nothing anywhere: silent, as the dev launcher was
        std::fs::remove_file(own.join(OWN_NOTIFY)).unwrap();
        std::fs::remove_file(ach.join("ach-sound-normal.wav")).unwrap();
        let mut s = Sounds::quiet(None, own.clone(), ach.clone());
        assert_eq!(shape(&mut s, "ach/normal"), (1, 1.0, 0));
        assert_eq!(shape(&mut s, "xam/NotifyPopup"), (1, 1.0, 0));
        // and the player's file put there later is heard from the next notification on, whichever sound it asks for
        std::fs::write(own.join(OWN_NOTIFY), wav_file(1, 2, 48_000, 16, &[], &stereo16(&[(1000, -1000); 4]))).unwrap();
        assert_eq!(shape(&mut s, "ach/normal"), (2, 48_000.0, 8));
        assert_eq!(
            shape(&mut s, "xam/NotifyPopup"),
            (2, 48_000.0, 8),
            "not the silence the pack's missing NotifyPopup was kept as"
        );
        for d in [own, ach, packed] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    /// With the player's own sound there is nothing to fetch: the 404 the log told of each start would say the toasts were silent when
    /// the player's file plays them.
    #[test]
    fn the_regular_achievement_sound_is_not_fetched_while_the_players_own_reads() {
        let own = folder("fetch");
        assert!(ach_fetch_wanted(&own), "no file: fetched, as it was");
        std::fs::write(own.join(OWN_NOTIFY), b"not a sound").unwrap();
        assert!(ach_fetch_wanted(&own), "a file that does not read does not stand in for it");
        std::fs::write(own.join(OWN_NOTIFY), wav_file(1, 2, 48_000, 16, &[], &stereo16(&[(1, 2)]))).unwrap();
        assert!(!ach_fetch_wanted(&own));
        std::fs::remove_dir_all(own).unwrap();
    }
}
