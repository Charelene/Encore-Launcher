//! LicencePlates (Philipp55112/fh2-licence-plate 1.0.0, made by Philipp55112; its README: "Please do not reupload without credit"): HORIZON
//! licence plates on 335 stock cars, an in-game plate editor in the garage, plate lamps, plates that fall off in crashes. Required for FH2MP:
//! each player's plate goes to the other players (FH2MP's mod state channel), who draw it on that player's car with the mod's own generator.
//!
//! The release is one FH2 Extra Options mod, `LicencePlates/` (its `mod.json`, `media/` and `plugins/PlateLight.dll`, which Extra Options
//! loads), so it is put in `mods/Forza Horizon 2/LicencePlates` as it is. The player's `plugins/PlateLight.ini` holds their plate (the
//! editor saves it there) and their lamp settings: it is kept when the package is installed again. The mod's cars are carbin patches
//! (`<car>.carbin.json`); Extra Options applies them over the winning complete carbin in `loadorder.txt` order, and a later complete carbin
//! replaces earlier patches (its docs/CARBIN.md). PoliceLightbars' package carries complete carbins of 31 cars that also have plates, so
//! LicencePlates stays after it in the list. Another copy of the mod (another folder with `plugins/PlateLight.dll`: an older test build, a
//! hand install under another name) would hook the game twice and is moved to `fh2mp/mods-off`.

use std::io::Read;
use std::path::{Path, PathBuf};

use encore_core::download::{sha256_bytes, sha256_file};
use encore_core::paths::atomic_write;

use crate::extra::EXTRA_MODS_DIR;
use crate::pins::LICENCE_PLATES;
use crate::shim::{Did, ShimError};

pub const PACKAGE: &str = "LicencePlates";
/// In the package: the plugin Extra Options loads, and the player's settings (their plate).
pub const DLL: &str = "plugins/PlateLight.dll";
pub const INI: &str = "plugins/PlateLight.ini";
/// What the install wrote: "LicencePlates <version>\n<files> files\n".
pub const MARKER: &str = "fh2mp-install.txt";
/// The release's files (1.0.0: 1160).
pub const FILE_COUNT: usize = 1160;
/// The package PoliceLightbars is installed as (crate::lightbars): LicencePlates goes after it in Extra Options' list.
const AFTER: &[&str] = &[crate::lightbars::PACKAGE];
const ROOT: &str = "LicencePlates/";

fn err(what: &str, e: impl std::fmt::Display) -> ShimError {
    ShimError(format!("could not install LicencePlates: {what}: {e}"))
}

pub fn package_dir(folder: &Path) -> PathBuf {
    folder.join(EXTRA_MODS_DIR).join(PACKAGE)
}

fn marker_text(files: usize) -> String {
    format!("{PACKAGE} {}\n{files} files\n", LICENCE_PLATES.version)
}

/// The pinned plugin is in the package and the package is a complete install of this version.
pub fn installed(folder: &Path) -> bool {
    let dir = package_dir(folder);
    sha256_file(&dir.join(DLL)).ok().as_deref() == Some(LICENCE_PLATES.dll_sha256)
        && std::fs::read_to_string(dir.join(MARKER)).is_ok_and(|t| t == marker_text(FILE_COUNT))
}

/// A path inside the zip below `LicencePlates/`, as path parts; None for a folder entry, anything outside it, or anything that could leave
/// the folder it is put in.
fn package_parts(name: &str) -> Option<Vec<&str>> {
    let rel = name.strip_prefix(ROOT)?;
    if rel.is_empty() || rel.ends_with('/') {
        return None;
    }
    let parts: Vec<&str> = rel.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    (!parts.is_empty() && !rel.starts_with(['/', '\\']) && !parts.iter().any(|p| *p == "." || *p == ".." || p.contains(':'))).then_some(parts)
}

fn join(base: &Path, parts: &[&str]) -> PathBuf {
    parts.iter().fold(base.to_path_buf(), |p, s| p.join(s))
}

/// Extra Options' list with LicencePlates in it, after every package of AFTER (a CRLF file, as Extra Options writes it, without a byte order
/// mark). -> whether the file changed.
pub fn load_order(folder: &Path) -> Result<bool, ShimError> {
    let path = folder.join(EXTRA_MODS_DIR).join("loadorder.txt");
    let raw = match std::fs::read(&path) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(err("mods\\Forza Horizon 2\\loadorder.txt", e)),
    };
    let eol = if raw.contains(&b'\n') && !raw.windows(2).any(|w| w == b"\r\n") {
        "\n"
    } else {
        "\r\n"
    };
    let text = String::from_utf8_lossy(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw)).replace("\r\n", "\n");
    let lines: Vec<String> = text.split('\n').filter(|l| !l.trim().is_empty()).map(str::to_string).collect();
    let is = |l: &str, name: &str| l.trim().eq_ignore_ascii_case(name);
    let mut out: Vec<String> = lines.iter().filter(|l| !is(l, PACKAGE)).cloned().collect();
    let at = out.iter().rposition(|l| AFTER.iter().any(|a| is(l, a))).map(|i| i + 1);
    match (lines.iter().position(|l| is(l, PACKAGE)), at) {
        // listed, and after the packages it must follow: as it is
        (Some(i), Some(a)) if i >= a => return Ok(false),
        (Some(_), None) => return Ok(false),
        (_, Some(a)) => out.insert(a, PACKAGE.into()),
        (None, None) => out.push(PACKAGE.into()),
    }
    let data: String = out.iter().map(|l| format!("{l}{eol}")).collect();
    if data.as_bytes() == raw.as_slice() {
        return Ok(false);
    }
    std::fs::create_dir_all(path.parent().unwrap())
        .and_then(|_| atomic_write(&path, data.as_bytes(), 0o644, false))
        .map_err(|e| err("mods\\Forza Horizon 2\\loadorder.txt", e))?;
    Ok(true)
}

/// Other folders in mods\Forza Horizon 2 that carry the plugin (plugins\PlateLight.dll) go to fh2mp\mods-off (two copies would hook the game
/// twice). -> what was moved.
fn retire_other_copies(folder: &Path) -> Result<Did, ShimError> {
    let mut did = Did::new();
    let mods = folder.join(EXTRA_MODS_DIR);
    let Ok(entries) = std::fs::read_dir(&mods) else {
        return Ok(did);
    };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if !p.is_dir() || name.eq_ignore_ascii_case(PACKAGE) || name.contains(".fh2mp-") || !p.join(DLL).is_file() {
            continue;
        }
        let off = folder.join("fh2mp").join("mods-off");
        let mut dest = off.join(&name);
        let mut k = 2;
        while dest.exists() {
            dest = off.join(format!("{name} ({k})"));
            k += 1;
        }
        std::fs::create_dir_all(&off)
            .and_then(|_| std::fs::rename(&p, &dest))
            .map_err(|x| err(&format!("mods\\Forza Horizon 2\\{name}"), x))?;
        did.push(format!(
            "moved mods\\Forza Horizon 2\\{name} to {} (another copy of LicencePlates' plugin; FH2MP installs the pinned one)",
            dest.display()
        ));
    }
    Ok(did)
}

/// Installs the pinned release (`zip_path`, checked against the pin by the download) into the Azimuth folder `folder`. The package is built
/// beside its place and swapped in whole; the player's PlateLight.ini (their plate) is carried over. -> what was done.
pub fn install(folder: &Path, zip_path: &Path) -> Result<Did, ShimError> {
    let mut did = Did::new();
    let f = std::fs::File::open(zip_path).map_err(|e| err("the release", e))?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| err("the release", e))?;
    let dir = package_dir(folder);
    let work = dir.with_file_name(format!("{PACKAGE}.fh2mp-tmp"));
    let old = dir.with_file_name(format!("{PACKAGE}.fh2mp-old"));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| err(&work.display().to_string(), e))?;
    let mut files = 0usize;
    let mut dll = None;
    let result = (|| -> Result<(), ShimError> {
        for i in 0..z.len() {
            let mut e = z.by_index(i).map_err(|e| err("the release", e))?;
            let name = e.name().map_err(|x| err("the release", x))?.replace('\\', "/");
            if e.is_dir() {
                continue;
            }
            let parts = package_parts(&name).ok_or_else(|| err("the release", format!("the entry {name} is not inside LicencePlates/")))?;
            let target = join(&work, &parts);
            std::fs::create_dir_all(target.parent().unwrap()).map_err(|x| err(&target.display().to_string(), x))?;
            if parts.join("/") == DLL {
                let mut data = Vec::new();
                e.read_to_end(&mut data).map_err(|x| err(DLL, x))?;
                std::fs::write(&target, &data).map_err(|x| err(DLL, x))?;
                dll = Some(sha256_bytes(&data));
            } else {
                let mut w = std::fs::File::create(&target).map_err(|x| err(&target.display().to_string(), x))?;
                std::io::copy(&mut e, &mut w).map_err(|x| err(&target.display().to_string(), x))?;
            }
            files += 1;
        }
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_dir_all(&work);
        return Err(e);
    }
    if dll.as_deref() != Some(LICENCE_PLATES.dll_sha256) || files != FILE_COUNT {
        let _ = std::fs::remove_dir_all(&work);
        return Err(err(
            "the release",
            format!("not the pinned build ({files} files, plugin {})", dll.as_deref().unwrap_or("missing")),
        ));
    }
    let fail = |what: &str, e: std::io::Error| err(what, e);
    let mine = dir.join(INI);
    let kept = mine.is_file();
    if kept {
        std::fs::copy(&mine, work.join(INI)).map_err(|e| fail(INI, e))?;
    }
    std::fs::write(work.join(MARKER), marker_text(files)).map_err(|e| fail(MARKER, e))?;
    let _ = std::fs::remove_dir_all(&old);
    if dir.exists() {
        std::fs::rename(&dir, &old).map_err(|e| fail(&dir.display().to_string(), e))?;
    }
    if let Err(e) = std::fs::rename(&work, &dir) {
        let _ = std::fs::rename(&old, &dir);
        return Err(fail(&dir.display().to_string(), e));
    }
    let _ = std::fs::remove_dir_all(&old);
    did.push(format!(
        "installed mods\\Forza Horizon 2\\{PACKAGE} ({files} files){}",
        if kept { ", your plate (plugins\\PlateLight.ini) kept" } else { "" }
    ));
    did.extend(retire_other_copies(folder)?);
    if load_order(folder)? {
        did.push(format!("put {PACKAGE} in Extra Options' mod list"));
    }
    did.push(format!(
        "installed {} {} ({}) from its release",
        LICENCE_PLATES.name, LICENCE_PLATES.version, LICENCE_PLATES.author
    ));
    Ok(did)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("encore-plates-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn zip_of(path: &Path, entries: &[(&str, &[u8])]) {
        let mut w = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        for (name, data) in entries {
            if name.ends_with('/') {
                w.add_directory(name.trim_end_matches('/'), opts).unwrap();
            } else {
                w.start_file(*name, opts).unwrap();
                w.write_all(data).unwrap();
            }
        }
        w.finish().unwrap();
    }

    fn order(az: &Path) -> String {
        std::fs::read_to_string(az.join(EXTRA_MODS_DIR).join("loadorder.txt")).unwrap()
    }

    #[test]
    fn entries_outside_the_package_or_leaving_it_are_refused() {
        assert_eq!(
            package_parts("LicencePlates/plugins/PlateLight.dll"),
            Some(vec!["plugins", "PlateLight.dll"])
        );
        assert_eq!(package_parts("LicencePlates/media/"), None);
        for bad in [
            "other/x",
            "LicencePlates/../x",
            "LicencePlates/a/../../x",
            "LicencePlates//x",
            "LicencePlates/C:/x",
            "x",
        ] {
            assert!(package_parts(bad).is_none(), "{bad}");
        }
    }

    /// Listed once, after PoliceLightbars whichever was installed first; a list that already has it in its place is left alone.
    #[test]
    fn the_package_goes_after_police_lightbars() {
        let az = tmp("order");
        let list = az.join(EXTRA_MODS_DIR).join("loadorder.txt");
        std::fs::create_dir_all(list.parent().unwrap()).unwrap();
        std::fs::write(&list, b"Extra Options - Garage Revving\r\nAvatar Driver\r\n").unwrap();
        assert!(load_order(&az).unwrap());
        assert_eq!(order(&az), "Extra Options - Garage Revving\r\nAvatar Driver\r\nLicencePlates\r\n");
        assert!(!load_order(&az).unwrap(), "nothing twice");
        std::fs::write(&list, b"LicencePlates\r\nAvatar Driver\r\nPoliceLightbars\r\nZS Extra Tyres Common\r\n").unwrap();
        assert!(load_order(&az).unwrap());
        assert_eq!(
            order(&az),
            "Avatar Driver\r\nPoliceLightbars\r\nLicencePlates\r\nZS Extra Tyres Common\r\n"
        );
        assert!(!load_order(&az).unwrap());
        std::fs::write(&list, b"policelightbars\nlicenceplates\n").unwrap();
        assert!(!load_order(&az).unwrap(), "names in another case are the same");
        std::fs::write(&list, b"licenceplates\npolicelightbars\n").unwrap();
        assert!(load_order(&az).unwrap());
        assert_eq!(order(&az), "policelightbars\nLicencePlates\n", "the file's own line ends");
        std::fs::remove_dir_all(&az).ok();
    }

    /// A release that is not the pin leaves nothing, and the player's package as it was.
    #[test]
    fn a_release_that_is_not_the_pin_leaves_nothing() {
        let d = tmp("notpin");
        let az = d.join("az");
        std::fs::create_dir_all(package_dir(&az).join("plugins")).unwrap();
        std::fs::write(package_dir(&az).join(INI), b"[Plate]\r\nText=\"MINE\"\r\n").unwrap();
        let release = d.join("release.zip");
        zip_of(
            &release,
            &[
                ("LicencePlates/", b""),
                ("LicencePlates/mod.json", b"{}"),
                ("LicencePlates/plugins/PlateLight.dll", b"MZ not the build"),
            ],
        );
        assert!(install(&az, &release).is_err());
        assert!(!installed(&az) && !package_dir(&az).with_file_name("LicencePlates.fh2mp-tmp").exists());
        assert_eq!(std::fs::read(package_dir(&az).join(INI)).unwrap(), b"[Plate]\r\nText=\"MINE\"\r\n");
        let outside = d.join("outside.zip");
        zip_of(&outside, &[("LicencePlates/../evil.dll", b"x")]);
        assert!(install(&az, &outside).is_err());
        assert!(!d.join("az/mods/evil.dll").exists() && !d.join("evil.dll").exists());
        std::fs::remove_dir_all(&d).ok();
    }

    /// The real release, where this PC has it (S:\DevCache\tmp\licenceplates-1.0.0): every file, the plugin, the player's plate kept, another
    /// copy of the plugin moved out, the list; skipped elsewhere.
    #[test]
    fn the_pinned_release_installs() {
        let release = Path::new("S:/DevCache/tmp/licenceplates-1.0.0/zip/LicencePlates_1.0.0.zip");
        if !release.is_file() {
            eprintln!("skipped: no release here");
            return;
        }
        let az = tmp("real");
        let mods = az.join(EXTRA_MODS_DIR);
        std::fs::create_dir_all(package_dir(&az).join("plugins")).unwrap();
        std::fs::write(package_dir(&az).join(INI), b"[Plate]\r\nText=\"FH2MP{2}\"\r\nHidden=0\r\n").unwrap();
        std::fs::write(package_dir(&az).join("plugins/stale.txt"), b"old").unwrap();
        std::fs::create_dir_all(mods.join("HZN Kennzeichen Test/plugins")).unwrap();
        std::fs::write(mods.join("HZN Kennzeichen Test").join(DLL), b"MZ test build").unwrap();
        std::fs::write(mods.join("loadorder.txt"), b"PoliceLightbars\r\nHZN Kennzeichen Test\r\n").unwrap();
        let did = install(&az, release).unwrap();
        assert!(installed(&az), "{did:?}");
        let pkg = package_dir(&az);
        assert_eq!(
            std::fs::read(pkg.join(INI)).unwrap(),
            b"[Plate]\r\nText=\"FH2MP{2}\"\r\nHidden=0\r\n",
            "the player's plate"
        );
        assert!(!pkg.join("plugins/stale.txt").exists(), "the old package goes whole");
        assert!(pkg.join("mod.json").is_file() && pkg.join("plugins/PlateEditor_eu.bin").is_file());
        assert!(pkg.join("media/cars/_library/materials/badges/hzn_plate_lp3_sp.materialbin").is_file());
        assert!(!mods.join("HZN Kennzeichen Test").exists() && az.join("fh2mp/mods-off/HZN Kennzeichen Test").join(DLL).is_file());
        assert!(
            order(&az).starts_with("PoliceLightbars\r\n") && order(&az).contains("LicencePlates\r\n"),
            "{}",
            order(&az)
        );
        assert!(install(&az, release).is_ok() && installed(&az), "again over itself");
        std::fs::remove_file(pkg.join(INI)).unwrap();
        install(&az, release).unwrap();
        assert!(
            std::fs::read_to_string(pkg.join(INI)).unwrap().contains("HORIZON{0}"),
            "the release's own settings when the player has none"
        );
        eprintln!("{}", did.join("\n"));
        std::fs::remove_dir_all(&az).ok();
    }
}
