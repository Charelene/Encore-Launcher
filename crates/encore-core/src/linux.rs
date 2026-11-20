//! Linux: a Proton prefix with Microsoft's native shader compiler (launcher/fh2mp_launcher/linux_support.py), made without starting
//! Azimuth or the game. Wine's own d3dcompiler_47 does not compile Azimuth's shaders.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::download::{self, Entry, sha256_bytes, sha256_file};
use crate::paths::atomic_write;

/// The DirectX SDK cab with the 64-bit d3dcompiler_47.dll, from Microsoft.
pub const CAB_URL: &str = "https://download.microsoft.com/download/B/0/C/B0C80BA3-8AD6-4958-810B-6882485230B5/standalonesdk/Installers/61d57a7a82309cd161a854a6f4619e52.cab";
pub const CAB_NAME: &str = "d3dcompiler47-x64.cab";
pub const CAB_SIZE: u64 = 1776364;
pub const CAB_SHA256: &str = "f736e161547095bb8d98c636b85fdfeb4070fefeee3c3745db3ce88f6eb1d9de";
pub const CAB_MEMBER: &str = "fil3585cb2ea5db13cc0838f8d06b5c9679";
pub const DLL_SHA256: &str = "e994847e01a6f1e4cbdc5a864616ac262f67ee4f14db194984661a8d927ab7f4";
/// A native compiler that came with the player's game is also usable.
pub const NATIVE_HASHES: [&str; 2] = [DLL_SHA256, "4432bbd1a390874f3f0a503d45cc48d346abc3a8c0213c289f4b615bf0ee84f3"];

#[derive(Debug, Clone, PartialEq)]
pub struct LinuxError(pub String);

impl std::fmt::Display for LinuxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LinuxError {}

fn fail(s: impl Into<String>) -> LinuxError {
    LinuxError(s.into())
}

pub fn compiler_path(prefix: &Path) -> PathBuf {
    prefix.join("pfx/drive_c/windows/system32/d3dcompiler_47.dll")
}

/// The prefix exists and has a native compiler.
pub fn ready(prefix: &Path) -> bool {
    !prefix.as_os_str().is_empty()
        && prefix.join("pfx/system.reg").is_file()
        && sha256_file(&compiler_path(prefix)).is_ok_and(|h| NATIVE_HASHES.contains(&h.as_str()))
}

const PROTON_FAILED: &str = "Could not prepare Linux support. Check that Proton and Steam are installed, then retry.";
const UNPACK_FAILED: &str = "Could not unpack Microsoft's shader compiler. Retry Play.";

/// Runs a setup program in the player's environment and waits for it: `failed` is the error when it does not start or does not succeed.
pub(crate) fn run(
    argv: &[&std::ffi::OsStr],
    env: &[(String, String)],
    cancelled: &dyn Fn() -> bool,
    timeout: Duration,
    failed: &str,
) -> Result<(), LinuxError> {
    let mut cmd = Command::new(argv[0]);
    cmd.args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .env_clear()
        .envs(crate::launch::host_env());
    cmd.envs(env.iter().map(|(k, v)| (k, v)));
    let mut child = cmd.spawn().map_err(|_| fail(failed))?;
    let deadline = Instant::now() + timeout;
    let result = loop {
        match child.try_wait() {
            Ok(Some(st)) if st.success() => break Ok(()),
            Ok(Some(_)) | Err(_) => break Err(fail(failed)),
            Ok(None) => {}
        }
        if cancelled() {
            break Err(fail("Setup cancelled."));
        }
        if Instant::now() >= deadline {
            break Err(fail("Setup timed out. Close any running Azimuth process and try again."));
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    if matches!(child.try_wait(), Ok(None)) {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn which(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join(name)).find(|p| p.is_file()))
}

/// cabextract: the system's, else the one CrossOver carries (macOS, crossover.rs).
fn cabextract() -> Option<PathBuf> {
    which("cabextract").or_else(|| crate::crossover::find().map(|b| b.join("cabextract")).filter(|c| c.is_file()))
}

/// The pinned compiler from Microsoft's cab (cabextract when there is one, else butler's extractor); either way it must hash to the pin.
pub fn compiler_bytes(cache: &Path, progress: &mut dyn FnMut(u64, u64), cancelled: &dyn Fn() -> bool) -> Result<Vec<u8>, LinuxError> {
    let e = Entry {
        name: CAB_NAME.into(),
        sha256: CAB_SHA256.into(),
        size: CAB_SIZE,
    };
    let cab = download::fetch(CAB_URL, &e, &cache.join("linux"), progress, cancelled).map_err(|e| fail(e.to_string()))?;
    let mut nonce = [0u8; 8];
    getrandom::fill(&mut nonce).expect("the system's random source");
    let out = std::env::temp_dir().join(format!("encore-compiler-{}", download::hex(&nonce)));
    std::fs::create_dir_all(&out).map_err(|e| fail(e.to_string()))?;
    let result = (|| {
        match cabextract() {
            Some(c) => run(
                &[
                    c.as_os_str(),
                    "-q".as_ref(),
                    "-F".as_ref(),
                    CAB_MEMBER.as_ref(),
                    "-d".as_ref(),
                    out.as_os_str(),
                    cab.as_os_str(),
                ],
                &[],
                cancelled,
                Duration::from_secs(180),
                UNPACK_FAILED,
            )?,
            None => {
                let butler = crate::itch::binary(cache, progress, cancelled).map_err(|e| fail(e.0))?;
                run(
                    &[butler.as_os_str(), "extract".as_ref(), cab.as_os_str(), "--dir".as_ref(), out.as_os_str()],
                    &[],
                    cancelled,
                    Duration::from_secs(180),
                    UNPACK_FAILED,
                )?
            }
        }
        let data = std::fs::read(out.join(CAB_MEMBER)).map_err(|e| fail(e.to_string()))?;
        if sha256_bytes(&data) != DLL_SHA256 {
            return Err(fail("The Microsoft shader compiler failed its checksum check."));
        }
        Ok(data)
    })();
    let _ = std::fs::remove_dir_all(&out);
    result
}

/// Play's Proton step: the prefix the game starts in ([`crate::launch::proton_target`]) gets Microsoft's shader compiler, the prefix itself
/// made first when there is none ([`prepare`]). Nothing to do on Windows, with Wine or the player's own command, or when the prefix is
/// ready. -> what was done, for the player's notes.
pub fn ensure_prefix(
    s: &crate::settings::Settings,
    folder: &Path,
    title: &crate::azimuth::Title,
    config_dir: &Path,
    cache: &Path,
    progress: &mut dyn FnMut(u64, u64),
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<String>, LinuxError> {
    let Some((proton, prefix)) = crate::launch::proton_target(s, folder, title, config_dir).map_err(|e| fail(e.0))? else {
        return Ok(None);
    };
    if ready(&prefix) {
        return Ok(None);
    }
    let t0 = Instant::now();
    tracing::info!(target: "linux", proton = %proton.display(), prefix = %prefix.display(), "linux.prefix_preparing");
    prepare(&proton, &prefix, cache, progress, cancelled).inspect_err(
        |e| tracing::warn!(target: "linux", proton = %proton.display(), prefix = %prefix.display(), error = %e, "linux.prefix_failed"),
    )?;
    tracing::info!(target: "linux", prefix = %prefix.display(), elapsed_ms = t0.elapsed().as_millis() as u64, "linux.prefix_ready");
    Ok(Some(format!(
        "Prepared the Proton prefix {} with Microsoft's shader compiler.",
        prefix.display()
    )))
}

/// Makes the prefix with `proton run wineboot -u` when there is none (only in an empty folder) and puts the compiler in, keeping the one
/// it replaces as `.before-fh2mp[-N]`.
pub fn prepare(
    proton: &Path,
    prefix: &Path,
    cache: &Path,
    progress: &mut dyn FnMut(u64, u64),
    cancelled: &dyn Fn() -> bool,
) -> Result<(), LinuxError> {
    if ready(prefix) {
        return Ok(());
    }
    let data = compiler_bytes(cache, progress, cancelled)?;
    if cancelled() {
        return Err(fail("Setup cancelled."));
    }
    let registry = prefix.join("pfx/system.reg");
    if !registry.is_file() {
        if std::fs::read_dir(prefix).is_ok_and(|mut d| d.next().is_some()) {
            return Err(fail("Choose an empty dedicated Proton prefix folder, or an existing Proton prefix."));
        }
        std::fs::create_dir_all(prefix).map_err(|e| fail(e.to_string()))?;
        let steam = crate::azimuth::steam_roots()
            .into_iter()
            .next()
            .unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".local/share/Steam"));
        let env = [
            ("STEAM_COMPAT_DATA_PATH".to_string(), prefix.display().to_string()),
            ("STEAM_COMPAT_CLIENT_INSTALL_PATH".to_string(), steam.display().to_string()),
        ];
        run(
            &[proton.as_os_str(), "run".as_ref(), "wineboot.exe".as_ref(), "-u".as_ref()],
            &env,
            cancelled,
            Duration::from_secs(180),
            PROTON_FAILED,
        )?;
    }
    if !registry.is_file() {
        return Err(fail("Proton did not create its prefix. Check your Proton installation and retry."));
    }
    if cancelled() {
        return Err(fail("Setup cancelled."));
    }
    install_compiler(&compiler_path(prefix), &data, &|| ready(prefix))
}

/// Puts the compiler at `target` (a prefix's system32), keeping the one it replaces as `.before-fh2mp[-N]`; `ready` confirms it, else the
/// old file is put back.
pub(crate) fn install_compiler(target: &Path, data: &[u8], ready: &dyn Fn() -> bool) -> Result<(), LinuxError> {
    std::fs::create_dir_all(target.parent().unwrap()).map_err(|e| fail(e.to_string()))?;
    let backup = target.exists().then(|| {
        let mut b = PathBuf::from(format!("{}.before-fh2mp", target.display()));
        let mut n = 1;
        while b.exists() {
            b = PathBuf::from(format!("{}.before-fh2mp-{n}", target.display()));
            n += 1;
        }
        b
    });
    if let Some(b) = &backup {
        std::fs::copy(target, b).map_err(|e| fail(e.to_string()))?;
    }
    let r = atomic_write(target, data, 0o644, false).map_err(|e| fail(e.to_string())).and_then(|_| {
        if ready() {
            Ok(())
        } else {
            Err(fail("The native shader compiler could not be verified after installation."))
        }
    });
    if r.is_err() {
        match &backup {
            Some(b) => {
                let _ = std::fs::copy(b, target);
            }
            None => {
                let _ = std::fs::remove_file(target);
            }
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prefix_is_ready_with_a_native_compiler_only() {
        let d = std::env::temp_dir().join(format!("encore-linux-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        assert!(!ready(&d));
        std::fs::create_dir_all(d.join("pfx/drive_c/windows/system32")).unwrap();
        std::fs::write(d.join("pfx/system.reg"), b"").unwrap();
        std::fs::write(compiler_path(&d), b"wine's own").unwrap();
        assert!(!ready(&d));
        let _ = std::fs::remove_dir_all(&d);
    }
}
