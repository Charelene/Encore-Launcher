//! The dash's sounds: the 360's own UI sounds from the asset pack, mixed on the default output device. A sound is named `<source>/<name>`:
//! `cue/<cue>` is a cue of the dash's sound bank (dash.xsb), played with the pitch its sound carries and, for a cue whose event varies, a
//! pitch picked between the event's limits each time (sounds/cue/cues.tsv); `xam/`, `hud/` and `dash/` are the loose files
//! (sharedres://, xam://, the Guide's), played as they are. Without a device or a pack the dash is silent and says so once in the log.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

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

/// A cue's line in cues.tsv: its pitch in cents and, for a varying event, the lowest and highest pitch it may pick.
#[derive(Clone, Copy, Debug, PartialEq)]
struct CueInfo {
    pitch: f32,
    vary: Option<(f32, f32)>,
}

/// cues.tsv: `cue wave pitch_cents event variation`. A play-wave-with-variation event (4) stores its pitch limits as two big-endian i16
/// cents at bytes 5 and 7 of the variation bytes (my reading of the bytes: every varying cue of the bank reads as a sensible range there,
/// e.g. roll_on -100..+100 and roll_off -269..-220 on the same wave). Its volume variation is not applied.
fn cue_table(text: &str) -> HashMap<String, CueInfo> {
    let mut out = HashMap::new();
    for line in text.lines().skip(1) {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 4 {
            continue;
        }
        let pitch = f[2].parse::<f32>().unwrap_or(0.0);
        let vary = (f[3] == "4").then(|| f.get(4).copied().unwrap_or("")).and_then(|hex| {
            let b: Vec<u8> = (0..hex.len() / 2)
                .filter_map(|i| u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok())
                .collect();
            let lo = i16::from_be_bytes([*b.get(5)?, *b.get(6)?]) as f32;
            let hi = i16::from_be_bytes([*b.get(7)?, *b.get(8)?]) as f32;
            (lo <= hi).then_some((lo, hi))
        });
        out.insert(f[0].to_string(), CueInfo { pitch, vary });
    }
    out
}

struct Voice {
    wav: Arc<Wav>,
    pos: f64,
    step: f64,
}

pub struct Sounds {
    _stream: Option<cpal::Stream>,
    voices: Arc<Mutex<Vec<Voice>>>,
    out_rate: f32,
    loaded: HashMap<String, Arc<Wav>>,
    cues: HashMap<String, CueInfo>,
    pack: Option<Pack>,
    seed: u64,
    pub on: bool,
}

/// At most this many sounds at once; moving the focus quickly overlaps the roll-on, and the oldest gives way.
const MAX_VOICES: usize = 12;

impl Sounds {
    pub fn new(pack: Option<Pack>, on: bool) -> Sounds {
        let voices: Arc<Mutex<Vec<Voice>>> = Arc::new(Mutex::new(Vec::new()));
        let (stream, out_rate) = match open(voices.clone()) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!(target: "sound", error = %e, effect = "the dash is silent", "sound.no_device");
                (None, 48000.0)
            }
        };
        let cues = pack
            .as_ref()
            .and_then(|p| p.bytes("sounds/cue/cues.tsv"))
            .map(|b| cue_table(&String::from_utf8_lossy(&b)))
            .unwrap_or_default();
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1)
            | 1;
        Sounds {
            _stream: stream,
            voices,
            out_rate,
            loaded: HashMap::new(),
            cues,
            pack,
            seed,
            on,
        }
    }

    fn rand(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Starts `name` (`cue/slot_roll_on`, `xam/btn_Focus`, ...) over whatever is playing.
    pub fn play(&mut self, name: &str) {
        if !self.on || self._stream.is_none() {
            return;
        }
        let w = match self.loaded.get(name) {
            Some(w) => w.clone(),
            None => {
                let Some(w) = self
                    .pack
                    .as_ref()
                    .and_then(|p| p.bytes(&format!("sounds/{name}.wav")))
                    .and_then(|b| wav(&b))
                else {
                    tracing::warn!(target: "sound", sound = name, "sound.missing");
                    self.loaded.insert(
                        name.to_string(),
                        Arc::new(Wav {
                            channels: 1,
                            rate: 1.0,
                            data: vec![],
                        }),
                    );
                    return;
                };
                let w = Arc::new(w);
                self.loaded.insert(name.to_string(), w.clone());
                w
            }
        };
        if w.data.is_empty() {
            return;
        }
        let mut cents = 0.0;
        if let Some(cue) = name.strip_prefix("cue/").and_then(|c| self.cues.get(c).copied()) {
            cents = cue.pitch;
            if let Some((lo, hi)) = cue.vary {
                cents += lo + (hi - lo) * self.rand();
            }
        }
        let step = (w.rate / self.out_rate) as f64 * 2f64.powf(cents as f64 / 1200.0);
        let mut v = self.voices.lock().unwrap_or_else(|e| e.into_inner());
        if v.len() >= MAX_VOICES {
            v.remove(0);
        }
        v.push(Voice { wav: w, pos: 0.0, step });
    }
}

fn open(voices: Arc<Mutex<Vec<Voice>>>) -> Result<(Option<cpal::Stream>, f32), String> {
    let dev = cpal::default_host().default_output_device().ok_or("no output device")?;
    let cfg = dev.default_output_config().map_err(|e| e.to_string())?;
    let fmt = cfg.sample_format();
    let config: cpal::StreamConfig = cfg.into();
    let channels = config.channels as usize;
    let rate = config.sample_rate.0 as f32;
    let err = |e: cpal::StreamError| tracing::warn!(target: "sound", error = %e, "sound.stream_error");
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
    };
    let stream = match fmt {
        cpal::SampleFormat::F32 => {
            dev.build_output_stream(
                &config,
                move |data: &mut [f32], _| {
                    mix(data);
                    for s in data.iter_mut() {
                        *s = s.clamp(-1.0, 1.0);
                    }
                },
                err,
                None,
            )
        }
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
    fn the_cue_table_reads_pitch_and_variation() {
        let t = cue_table(
            "cue\twave\tpitch_cents\tevent\tvariation\nroll_on\t21\t0\t4\t0000000000ff9c00646bb480\ntwist_roll_L\t21\t-100\t1\t\nroll_off\t21\t0\t4\t0000000000fef3ff2497d640\n",
        );
        assert_eq!(
            t["roll_on"],
            CueInfo {
                pitch: 0.0,
                vary: Some((-100.0, 100.0))
            }
        );
        assert_eq!(t["twist_roll_L"], CueInfo { pitch: -100.0, vary: None });
        assert_eq!(t["roll_off"].vary, Some((-269.0, -220.0)));
    }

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
}
