//! Downloads that must be exactly one file: every download names its size and SHA-256 up front (a signed manifest entry, a pin the
//! launcher carries, or a registry's digest), is streamed to `<name>.part`, checked, and only then renamed into place. A file already in
//! place with the right hash is not fetched again. As updater.py `download_url`.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

/// The largest single download (the launcher's own packages are ~80 MB; PoliceLightbars 0.2.2's release zip is 639 MiB).
pub const MAX_ASSET: u64 = 1024 * 1024 * 1024;

/// What to fetch: the file name it gets, its exact size and SHA-256 (hex).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, PartialEq)]
pub enum DownloadError {
    /// The entry itself is not acceptable (a name with a path in it, no hash, too large).
    BadEntry(String),
    Failed(String),
    /// More bytes than the entry says, or another hash.
    Mismatch,
    Cancelled,
}

impl std::fmt::Display for DownloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DownloadError::BadEntry(w) => write!(f, "the download entry is not acceptable ({w})"),
            DownloadError::Failed(w) => write!(f, "download failed ({w})"),
            DownloadError::Mismatch => f.write_str("the download does not match its checksum"),
            DownloadError::Cancelled => f.write_str("cancelled"),
        }
    }
}

impl std::error::Error for DownloadError {}

/// A file name that is one plain name: letters, digits, `._+-`, not starting with a dot.
pub fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c))
}

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

pub fn sha256_bytes(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Fetches `url` into `dir/<entry.name>` unless a file with the entry's hash is already there. -> its path. `progress(got, total)`.
pub fn fetch(
    url: &str,
    entry: &Entry,
    dir: &Path,
    progress: &mut dyn FnMut(u64, u64),
    cancelled: &dyn Fn() -> bool,
) -> Result<PathBuf, DownloadError> {
    let want = entry.sha256.to_ascii_lowercase();
    if entry.size > MAX_ASSET || want.len() != 64 || !want.chars().all(|c| c.is_ascii_hexdigit()) || !plain_name(&entry.name) {
        return Err(DownloadError::BadEntry(entry.name.clone()));
    }
    std::fs::create_dir_all(dir).map_err(|e| DownloadError::Failed(e.to_string()))?;
    let dest = dir.join(&entry.name);
    if sha256_file(&dest).is_ok_and(|h| h == want) {
        return Ok(dest);
    }
    let part = dir.join(format!("{}.part", entry.name));
    let result = stream(url, entry, &part, &want, progress, cancelled);
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result?;
    std::fs::rename(&part, &dest).map_err(|e| DownloadError::Failed(e.to_string()))?;
    Ok(dest)
}

fn stream(
    url: &str,
    entry: &Entry,
    part: &Path,
    want: &str,
    progress: &mut dyn FnMut(u64, u64),
    cancelled: &dyn Fn() -> bool,
) -> Result<(), DownloadError> {
    let resp = crate::api::get_stream(url, Duration::from_secs(30)).map_err(|e| DownloadError::Failed(e.to_string()))?;
    let mut body = resp.into_body();
    let mut r = body.as_reader();
    let mut f = std::fs::File::create(part).map_err(|e| DownloadError::Failed(e.to_string()))?;
    let (mut h, mut got) = (Sha256::new(), 0u64);
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = r.read(&mut buf).map_err(|e| DownloadError::Failed(e.to_string()))?;
        if n == 0 {
            break;
        }
        got += n as u64;
        if got > entry.size {
            return Err(DownloadError::Mismatch);
        }
        h.update(&buf[..n]);
        f.write_all(&buf[..n]).map_err(|e| DownloadError::Failed(e.to_string()))?;
        progress(got, entry.size);
        if cancelled() {
            return Err(DownloadError::Cancelled);
        }
    }
    f.sync_all().map_err(|e| DownloadError::Failed(e.to_string()))?;
    if got != entry.size || hex(&h.finalize()) != want {
        return Err(DownloadError::Mismatch);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_plain() {
        assert!(plain_name("fh2mp-shim-1.4.1.zip") && plain_name("HonkHonk_v0.4.0.zip"));
        for bad in ["", "../x.zip", "a/b.zip", ".hidden", "a b.zip", "a\\b"] {
            assert!(!plain_name(bad), "{bad}");
        }
    }

    #[test]
    fn a_file_already_in_place_is_not_fetched_and_a_bad_entry_is_refused() {
        let dir = std::env::temp_dir().join(format!("encore-dl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("x.bin"), b"hello").unwrap();
        let e = Entry {
            name: "x.bin".into(),
            sha256: sha256_bytes(b"hello"),
            size: 5,
        };
        // the URL is never asked for: the file is there with its hash
        assert_eq!(
            fetch("https://invalid.invalid/x.bin", &e, &dir, &mut |_, _| {}, &|| false).unwrap(),
            dir.join("x.bin")
        );
        let bad = Entry {
            name: "../x.bin".into(),
            ..e.clone()
        };
        assert!(matches!(
            fetch("https://invalid.invalid/", &bad, &dir, &mut |_, _| {}, &|| false),
            Err(DownloadError::BadEntry(_))
        ));
        std::fs::remove_dir_all(&dir).ok();
    }
}
