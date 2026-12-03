//! The Xbox One-style dash's UI sounds, played as the Guide plays its toast's: held in memory, handed to Windows' PlaySound. They are the
//! console's own (DashXB1Native's `assets\sounds\*.raw`, headerless 16-bit mono 48 kHz PCM), so nothing ships them: the player puts them in
//! `<config dir>/xb1-sounds/`. A missing file, or no sound device, leaves that sound silent; the dash runs the same.
//!
//! shortcut: PlaySound plays one sound at a time (a new one cuts the last), where the console mixes them; a mixer crate when that matters.

use std::collections::HashMap;
use std::path::Path;

/// The sounds the dash plays: Focus on a move that lands, Invoke on A, GoBack on B, DashLoad as Home first appears.
pub const NAMES: [&str; 4] = ["Focus", "Invoke", "GoBack", "DashLoad"];

pub struct Sounds {
    /// Name -> a whole WAV file; PlaySound reads it while it plays (SND_ASYNC), so it lives as long as the dash.
    wavs: HashMap<&'static str, Vec<u8>>,
}

impl Sounds {
    pub fn load(dir: &Path) -> Sounds {
        let mut wavs = HashMap::new();
        for name in NAMES {
            let path = dir.join(format!("{name}.raw"));
            match std::fs::read(&path) {
                // whole 16-bit samples, under 5 s: anything else is not the format these are
                Ok(pcm) if pcm.len() % 2 == 0 && !pcm.is_empty() && pcm.len() < 5 * 96_000 => {
                    wavs.insert(name, wav(&pcm));
                }
                Ok(pcm) => tracing::warn!(path = %path.display(), bytes = pcm.len(), "xb1 sound: not 16-bit 48 kHz mono PCM, left silent"),
                Err(_) => {}
            }
        }
        tracing::info!(dir = %dir.display(), loaded = wavs.len(), of = NAMES.len(), "xb1 sounds");
        Sounds { wavs }
    }

    /// Fire and forget; nothing when the sound is not loaded.
    pub fn play(&self, name: &str) {
        #[cfg(windows)]
        if let Some(w) = self.wavs.get(name) {
            use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
            // SAFETY: with SND_MEMORY | SND_ASYNC the first argument is the WAV image, which Windows reads on its own thread after this
            // returns, until the sound ends or another PlaySound replaces it. It is a Vec in `self.wavs`, never changed after load;
            // `Drop` stops the sound before the Vecs are freed.
            unsafe { PlaySoundW(w.as_ptr().cast(), std::ptr::null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
        }
        #[cfg(not(windows))]
        let _ = (&self.wavs, name);
    }
}

impl Drop for Sounds {
    /// The dash goes (another theme in Settings) while a sound may still play from `wavs`: it is stopped first.
    fn drop(&mut self) {
        #[cfg(windows)]
        if !self.wavs.is_empty() {
            use windows_sys::Win32::Media::Audio::PlaySoundW;
            // SAFETY: no pointer is passed; a null sound stops any waveform sound playing (PlaySound's documented way to stop one), so
            // the WAV image in `wavs` is not read after it.
            unsafe { PlaySoundW(std::ptr::null(), std::ptr::null_mut(), 0) };
        }
    }
}

/// `pcm` (16-bit mono 48 kHz) as a WAV file.
fn wav(pcm: &[u8]) -> Vec<u8> {
    let n = pcm.len() as u32;
    let mut w = Vec::with_capacity(44 + pcm.len());
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + n).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes()); // PCM
    w.extend_from_slice(&1u16.to_le_bytes()); // mono
    w.extend_from_slice(&48_000u32.to_le_bytes());
    w.extend_from_slice(&96_000u32.to_le_bytes()); // bytes a second
    w.extend_from_slice(&2u16.to_le_bytes()); // bytes a sample
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&n.to_le_bytes());
    w.extend_from_slice(pcm);
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_raw_sound_becomes_a_48_khz_mono_wav() {
        let w = wav(&[1, 2, 3, 4]);
        assert_eq!(w.len(), 48);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(w[4..8].try_into().unwrap()), 40);
        assert_eq!(u32::from_le_bytes(w[24..28].try_into().unwrap()), 48_000);
        assert_eq!(u32::from_le_bytes(w[40..44].try_into().unwrap()), 4);
        assert_eq!(&w[44..], &[1, 2, 3, 4]);
    }

    #[test]
    fn missing_or_odd_files_stay_silent() {
        let dir = std::env::temp_dir().join(format!("encore-xb1-sounds-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Focus.raw"), [0u8; 10]).unwrap();
        std::fs::write(dir.join("Invoke.raw"), [0u8; 9]).unwrap();
        let s = Sounds::load(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(s.wavs.keys().copied().collect::<Vec<_>>(), ["Focus"]);
        s.play("Nothing");
    }
}
