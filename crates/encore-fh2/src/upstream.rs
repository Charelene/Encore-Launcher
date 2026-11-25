//! Fetching a pinned third-party release (launcher/fh2mp_launcher/upstream.py): the FH2MP mirror first, the author's GitHub release
//! second; both must be exactly the pinned bytes. -> the files the pin names, by where they go in the Azimuth folder.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

use encore_core::download::{self, DownloadError, Entry, sha256_bytes};

use crate::pins::{MIRROR_BASE, Upstream};

#[derive(Debug, PartialEq)]
pub enum UpstreamError {
    NotPinned(String),
    Download(String),
    Cancelled,
}

impl std::fmt::Display for UpstreamError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UpstreamError::NotPinned(s) | UpstreamError::Download(s) => f.write_str(s),
            UpstreamError::Cancelled => f.write_str("cancelled"),
        }
    }
}

impl std::error::Error for UpstreamError {}

pub type Files = BTreeMap<String, Vec<u8>>;

/// The pinned release zip `data` -> {Azimuth-folder file: bytes}. Refuses anything that is not exactly the pinned build.
pub fn extract(pin: &Upstream, data: &[u8]) -> Result<Files, UpstreamError> {
    if sha256_bytes(data) != pin.sha256 {
        return Err(UpstreamError::NotPinned(format!("the {} download is not the expected release", pin.name)));
    }
    let layout = || UpstreamError::NotPinned(format!("the {} release is not laid out as expected", pin.name));
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|_| layout())?;
    let mut read = |name: &str| -> Result<Vec<u8>, UpstreamError> {
        let mut v = Vec::new();
        z.by_name(name).map_err(|_| layout())?.read_to_end(&mut v).map_err(|_| layout())?;
        Ok(v)
    };
    let mut out = Files::new();
    for (src, dest) in pin.files {
        out.insert(dest.to_string(), read(src)?);
    }
    if sha256_bytes(&read(pin.dll)?) != pin.dll_sha256 {
        return Err(UpstreamError::NotPinned(format!("the {} DLL is not the expected build", pin.name)));
    }
    Ok(out)
}

/// Downloads `pin` into the cache (`cache`) and extracts it. The mirror is tried first; an unreachable, moved or different file there moves
/// on to the author's release.
pub fn fetch(pin: &Upstream, cache: &Path, progress: &mut dyn FnMut(u64, u64), cancelled: &dyn Fn() -> bool) -> Result<Files, UpstreamError> {
    let path = fetch_zip(pin, cache, progress, cancelled)?;
    let data = std::fs::read(&path).map_err(|e| UpstreamError::Download(e.to_string()))?;
    extract(pin, &data)
}

/// Downloads `pin` into the cache (`cache`) as fetch does, without reading it in: the zip's path, already checked against the pin's size
/// and SHA-256 (for a release too large to hold in memory, PoliceLightbars').
pub fn fetch_zip(
    pin: &Upstream,
    cache: &Path,
    progress: &mut dyn FnMut(u64, u64),
    cancelled: &dyn Fn() -> bool,
) -> Result<std::path::PathBuf, UpstreamError> {
    // a pin without a mirror ("") is fetched from its author's release only
    let sources: Vec<&str> = [pin.mirror, pin.url].into_iter().filter(|u| !u.is_empty()).collect();
    for url in sources.iter().copied() {
        if !(url.starts_with("https://github.com/") || url.starts_with(MIRROR_BASE)) {
            return Err(UpstreamError::NotPinned(format!(
                "refusing to download {} from anywhere but GitHub or the FH2MP mirror",
                pin.name
            )));
        }
    }
    let entry = Entry {
        name: pin.zip_name().to_string(),
        sha256: pin.sha256.to_string(),
        size: pin.size,
    };
    let mut last = None;
    for url in sources {
        match download::fetch(url, &entry, cache, progress, cancelled) {
            Ok(path) => return Ok(path),
            Err(DownloadError::Cancelled) => return Err(UpstreamError::Cancelled),
            Err(e) => {
                tracing::warn!(target: "upstream", pin = pin.key, url, error = %e, "upstream.source_failed");
                last = Some(e);
            }
        }
    }
    Err(UpstreamError::Download(format!(
        "{} could not be downloaded: {}",
        pin.name,
        last.map(|e| e.to_string()).unwrap_or_default()
    )))
}

/// A local copy of the pinned release (tests, rigs) -> extract()'s files.
pub fn read_zip(pin: &Upstream, path: &Path) -> Result<Files, UpstreamError> {
    extract(pin, &std::fs::read(path).map_err(|e| UpstreamError::Download(e.to_string()))?)
}
