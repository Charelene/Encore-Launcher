//! Signed release manifests on GitHub releases (launcher/fh2mp_launcher/updater.py). Trust does not come from GitHub or TLS alone: every
//! release carries `manifest.json` and `manifest.json.sig`, an Ed25519 signature made with a key that never touches GitHub. The manifest
//! lists each file with its SHA-256 and size; nothing is installed that a signed manifest does not name, and the download address is built
//! from the signed tag and file name, never taken from the network.

use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde_json::Value;

use crate::download::{self, DownloadError, Entry};
use crate::version::{newer, vkey};

/// The public half of the FH2MP release key (release/keygen.py; the private half stays with the maintainer). `FH2MP_RELEASE_PUBKEY`
/// replaces it for tests.
pub const RELEASE_PUBKEY_B64: &str = "zo6hBWSZYaeL9YsZOC03kHJ8MR9f4awtgndgWR9h0Ic=";
pub const MAX_MANIFEST: u64 = 256 * 1024;

#[derive(Debug, PartialEq)]
pub struct ManifestError(pub String);

impl std::fmt::Display for ManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ManifestError {}

fn err<T>(s: impl Into<String>) -> Result<T, ManifestError> {
    Err(ManifestError(s.into()))
}

/// `v1.4.1`, `1.4.1-rc2`: what a release tag may look like.
pub fn tag_ok(tag: &str) -> bool {
    let t = tag.strip_prefix('v').unwrap_or(tag);
    !t.is_empty() && t.len() <= 31 && t.starts_with(|c: char| c.is_ascii_digit()) && t.chars().all(|c| c.is_ascii_alphanumeric() || ".+-".contains(c))
}

pub fn release_pubkey() -> String {
    std::env::var("FH2MP_RELEASE_PUBKEY").unwrap_or_else(|_| RELEASE_PUBKEY_B64.to_string())
}

/// Ed25519 check of a base64 signature over `raw` with a base64 public key.
pub fn verify_signature(raw: &[u8], sig_b64: &str, pubkey_b64: &str) -> bool {
    let (Ok(pk), Ok(sig)) = (STANDARD.decode(pubkey_b64.trim()), STANDARD.decode(sig_b64.trim())) else {
        return false;
    };
    let (Ok(pk), Ok(sig)) = (<[u8; 32]>::try_from(pk.as_slice()), Signature::from_slice(&sig)) else {
        return false;
    };
    VerifyingKey::from_bytes(&pk).is_ok_and(|k| k.verify(raw, &sig).is_ok())
}

/// The signature first, then the format (schema 1, a tag). -> the manifest.
pub fn verify_manifest(raw: &[u8], sig_b64: &str, pubkey_b64: &str) -> Result<Value, ManifestError> {
    if pubkey_b64.is_empty() {
        return err("this build has no release key: updates are disabled");
    }
    if !verify_signature(raw, sig_b64, pubkey_b64) {
        return err("the release manifest signature is not valid");
    }
    let m: Value = serde_json::from_slice(raw).map_err(|_| ManifestError("the release manifest is not readable".into()))?;
    if m.get("schema") != Some(&Value::from(1)) || !m.get("tag").and_then(Value::as_str).is_some_and(tag_ok) {
        return err("the release manifest is not in a format this launcher understands");
    }
    Ok(m)
}

/// A manifest entry ({name, sha256, size}) as a download entry.
pub fn entry(v: &Value) -> Option<Entry> {
    Some(Entry {
        name: v.get("name")?.as_str()?.to_string(),
        sha256: v.get("sha256")?.as_str()?.to_string(),
        size: v.get("size")?.as_u64()?,
    })
}

/// One repository's releases.
#[derive(Clone, Debug)]
pub struct Releases {
    pub repo: String,
    /// https://github.com, or a private build's signed mirror.
    pub base: String,
    pub api: String,
    pub pubkey: String,
}

fn get_bytes(url: &str, limit: u64) -> Result<Vec<u8>, ManifestError> {
    let resp = crate::api::get_stream(url, Duration::from_secs(20)).map_err(|e| ManifestError(format!("cannot reach GitHub ({e})")))?;
    let mut body = resp.into_body();
    let data = body
        .with_config()
        .limit(limit + 1)
        .read_to_vec()
        .map_err(|e| ManifestError(format!("cannot reach GitHub ({e})")))?;
    if data.len() as u64 > limit {
        return err("the download is larger than expected");
    }
    Ok(data)
}

impl Releases {
    pub fn github(repo: &str) -> Releases {
        Releases {
            repo: repo.into(),
            base: "https://github.com".into(),
            api: "https://api.github.com".into(),
            pubkey: release_pubkey(),
        }
    }

    pub fn asset_url(&self, tag: &str, name: &str) -> Result<String, ManifestError> {
        if !tag_ok(tag) || !download::plain_name(name) {
            return err("refusing a suspicious file name");
        }
        Ok(format!("{}/{}/releases/download/{tag}/{name}", self.base, self.repo))
    }

    /// The newest published releases (no drafts), for the patch-notes card and Home > News: [{tag, name, body, url, prerelease,
    /// published}].
    pub fn list(&self, n: u32) -> Result<Vec<Value>, ManifestError> {
        let raw = get_bytes(&format!("{}/repos/{}/releases?per_page={n}", self.api, self.repo), 1_000_000)?;
        let rels: Vec<Value> = serde_json::from_slice(&raw).map_err(|_| ManifestError("GitHub sent something unexpected".into()))?;
        Ok(rels
            .into_iter()
            .filter(|r| r.get("draft") != Some(&Value::Bool(true)))
            .map(|r| {
                serde_json::json!({"tag": r["tag_name"].as_str().unwrap_or(""), "name": r["name"].as_str().unwrap_or(""),
                    "body": r["body"].as_str().unwrap_or(""), "url": r["html_url"].as_str().unwrap_or(""),
                    "prerelease": r["prerelease"].as_bool().unwrap_or(false),
                    "published": r["published_at"].as_str().unwrap_or("")})
            })
            .collect())
    }

    /// The highest version tag that has a manifest, pre-releases included: for the dev channel and pre-release launchers (GitHub's
    /// "latest" skips pre-releases). Highest, not newest: a hotfix of the stable line published after a release candidate of the next line
    /// must not take the candidate's testers back.
    pub fn highest_tag(&self) -> Result<String, ManifestError> {
        let raw = get_bytes(&format!("{}/repos/{}/releases?per_page=15", self.api, self.repo), 1_000_000)?;
        let rels: Vec<Value> = serde_json::from_slice(&raw).map_err(|_| ManifestError("GitHub sent something unexpected".into()))?;
        highest_with_manifest(&rels).ok_or_else(|| ManifestError("no release with a manifest was found".into()))
    }

    /// The signed manifest of `tag`, or of GitHub's latest release when None.
    pub fn fetch_manifest(&self, tag: Option<&str>) -> Result<Value, ManifestError> {
        if let Some(t) = tag
            && !tag_ok(t)
        {
            return err("invalid release tag");
        }
        let prefix = match tag {
            Some(t) => format!("{}/{}/releases/download/{t}/", self.base, self.repo),
            None => format!("{}/{}/releases/latest/download/", self.base, self.repo),
        };
        let raw = get_bytes(&format!("{prefix}manifest.json"), MAX_MANIFEST)?;
        let sig = get_bytes(&format!("{prefix}manifest.json.sig"), 4096)?;
        let m = verify_manifest(&raw, &String::from_utf8_lossy(&sig), &self.pubkey)?;
        if let Some(t) = tag
            && m["tag"] != t
        {
            return err("the manifest belongs to a different release");
        }
        Ok(m)
    }

    /// Downloads one manifest entry of release `tag` into `dir`, checked against the entry.
    pub fn download(
        &self,
        tag: &str,
        e: &Entry,
        dir: &Path,
        progress: &mut dyn FnMut(u64, u64),
        cancelled: &dyn Fn() -> bool,
    ) -> Result<PathBuf, DownloadError> {
        let url = self.asset_url(tag, &e.name).map_err(|x| DownloadError::BadEntry(x.0))?;
        download::fetch(&url, e, dir, progress, cancelled)
    }
}

/// The highest tag among GitHub release records that carry a manifest.json asset (drafts left out).
pub fn highest_with_manifest(rels: &[Value]) -> Option<String> {
    rels.iter()
        .filter(|r| r.get("draft") != Some(&Value::Bool(true)))
        .filter(|r| r["assets"].as_array().is_some_and(|a| a.iter().any(|x| x["name"] == "manifest.json")))
        .filter_map(|r| r["tag_name"].as_str().filter(|t| tag_ok(t)).map(str::to_string))
        .max_by_key(|t| vkey(t))
}

/// A signed manifest older than one this channel already served is a replay (or a deleted release): it would take files back. `seen` is
/// the newest tag seen on the channel; -> the tag to remember from now on.
pub fn refuse_replay(seen: Option<&str>, channel: &str, m: &Value) -> Result<String, ManifestError> {
    let tag = m["tag"].as_str().unwrap_or("");
    if let Some(s) = seen
        && newer(s, tag)
    {
        return err(format!(
            "the release manifest {tag} on the {channel} channel is older than {s}, which this launcher already saw"
        ));
    }
    Ok(tag.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn real() -> (Vec<u8>, String) {
        let d = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/release-v1.4.1/");
        (
            std::fs::read(format!("{d}manifest.json")).unwrap(),
            std::fs::read_to_string(format!("{d}manifest.json.sig")).unwrap(),
        )
    }

    #[test]
    fn the_real_v1_4_1_manifest_verifies_and_a_changed_byte_does_not() {
        let (raw, sig) = real();
        let m = verify_manifest(&raw, &sig, RELEASE_PUBKEY_B64).unwrap();
        assert_eq!((m["tag"].as_str(), m["minLauncher"].as_str()), (Some("v1.4.1"), Some("1.4.1")));
        let e = entry(&m["launcher"]["assets"]["windows-x64-installer"]).unwrap();
        assert_eq!((e.name.as_str(), e.size), ("FH2MP-Launcher-1.4.1-windows-x64-setup.exe", 35209608));
        let mut bad = raw.clone();
        let i = bad.iter().position(|&b| b == b'5').unwrap();
        bad[i] = b'6';
        assert_eq!(
            verify_manifest(&bad, &sig, RELEASE_PUBKEY_B64).unwrap_err().0,
            "the release manifest signature is not valid"
        );
        assert!(verify_manifest(&raw, &sig, "Lm0aUDJtUtC/upbOQOduZj5IGs3mWAyM0ix1BJpIZEs=").is_err());
    }

    #[test]
    fn replays_are_refused() {
        let m = serde_json::json!({"tag": "v1.4.0"});
        assert!(refuse_replay(Some("v1.4.1"), "stable", &m).is_err());
        assert_eq!(refuse_replay(Some("v1.3.5"), "stable", &m).unwrap(), "v1.4.0");
        assert_eq!(refuse_replay(None, "dev", &m).unwrap(), "v1.4.0");
    }

    #[test]
    fn tags_names_and_the_highest_release() {
        for ok in ["v1.4.1", "1.4.1-rc2", "v2.0.0+x"] {
            assert!(tag_ok(ok), "{ok}");
        }
        for bad in ["", "latest", "v1/../x", "v1.4.1 ", "vv1"] {
            assert!(!tag_ok(bad), "{bad}");
        }
        let r = Releases::github("Charelene/FH2MP");
        assert_eq!(
            r.asset_url("v1.4.1", "manifest.json").unwrap(),
            "https://github.com/Charelene/FH2MP/releases/download/v1.4.1/manifest.json"
        );
        assert!(r.asset_url("v1.4.1", "../x").is_err());
        let rels: Vec<Value> = serde_json::from_str(
            r#"[{"tag_name":"v1.5.0-rc1","assets":[{"name":"manifest.json"}]},{"tag_name":"v1.4.2","assets":[{"name":"manifest.json"}]},
               {"tag_name":"v1.6.0","draft":true,"assets":[{"name":"manifest.json"}]},{"tag_name":"v1.9.0","assets":[]}]"#,
        )
        .unwrap();
        assert_eq!(highest_with_manifest(&rels).as_deref(), Some("v1.5.0-rc1"));
    }
}
