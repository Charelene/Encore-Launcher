//! PoliceLightbars (suderek22/FH2_Lightbars, MIT): amber and blue roof lightbars from FH6 on 31 stock cars, as two Hood upgrades each.
//!
//! Its release is an FH2 Mod Platform car pack (`fh2-cars/PoliceLightbars`: the 31 cars' zips with the bars added, and the part makers' names
//! in `List_PartManufacturer.str` of each language) and `fh2-mods/PoliceLightbars.dll` (the database rows, the flashing). With Extra Options
//! the platform reads no `fh2-cars` pack in a game started for online play (its `car_packs.cpp`, `decide_eo_packs`), so the launcher installs
//! the pack as an Extra Options mod instead, which is read online and offline alike: `mods/Forza Horizon 2/PoliceLightbars`, with each car's
//! changed and new files (those whose name, CRC-32 or size differ from the player's own stock zip) in an in-zip override folder,
//! `media/cars/<car>/...` (laid out as Extra Options' own Model Fixes is), and the string tables at `media/Stripped/StringTables/<lang>/`. It
//! has no `database.json`: online the rows come with the server's copy of its car database (`/v1/gamedb/lightbars`), offline from the DLL.
//! A pack the player put in `fh2-cars` themselves is moved to `fh2mp/fh2-cars-off`, since a file in two places leaves a platform pack out.
//! The game files stay the player's: they are read from their game folder and copied only into their own Azimuth folder.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use encore_core::download::sha256_file;
use encore_core::paths::atomic_write;

use crate::addons::set_online_value;
use crate::extra::EXTRA_MODS_DIR;
use crate::pins::POLICE_LIGHTBARS;
use crate::shim::{Did, MODS_DIR, ShimError, keep_copy};

pub const DLL: &str = "PoliceLightbars.dll";
pub const PACKAGE: &str = "PoliceLightbars";
/// What the install wrote, so a complete install is told from a half one: "PoliceLightbars <version>\n<cars> cars, <files> files\n".
pub const MARKER: &str = "fh2mp-install.txt";
/// The add-on's name for the server (its copy of the car database, the session's gamedb_addons).
pub const ADDON: &str = "lightbars";
const CARS: &str = "fh2-cars/PoliceLightbars/media/cars/";
const STRINGS: &str = "fh2-cars/PoliceLightbars/media/Stripped/StringTables/";
/// The release's cars (its README's list).
pub const CAR_COUNT: usize = 31;

fn err(what: &str, e: impl std::fmt::Display) -> ShimError {
    ShimError(format!("could not install PoliceLightbars: {what}: {e}"))
}

pub fn package_dir(folder: &Path) -> PathBuf {
    folder.join(EXTRA_MODS_DIR).join(PACKAGE)
}

fn marker_text(cars: usize, files: usize) -> String {
    format!("{PACKAGE} {}\n{cars} cars, {files} files\n", POLICE_LIGHTBARS.version)
}

/// The pinned DLL is in fh2-mods and the package a complete install of this version.
pub fn installed(folder: &Path) -> bool {
    sha256_file(&folder.join(MODS_DIR).join(DLL)).ok().as_deref() == Some(POLICE_LIGHTBARS.dll_sha256)
        && std::fs::read_to_string(package_dir(folder).join(MARKER))
            .is_ok_and(|t| t.starts_with(&format!("{PACKAGE} {}\n{CAR_COUNT} cars, ", POLICE_LIGHTBARS.version)))
}

/// A path inside a zip, as path parts; None for anything that could leave the folder it is put in.
fn safe_parts(name: &str) -> Option<Vec<&str>> {
    let parts: Vec<&str> = name.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    (!parts.is_empty() && !name.starts_with(['/', '\\']) && !parts.iter().any(|p| *p == "." || *p == ".." || p.contains(':'))).then_some(parts)
}

fn join(base: &Path, parts: &[&str]) -> PathBuf {
    parts.iter().fold(base.to_path_buf(), |p, s| p.join(s))
}

/// The stock zip of `car` in `<mount>/media/cars` (the name as the game has it; a case-insensitive look on a case-sensitive file system).
fn stock_zip(mount: &Path, car: &str) -> Option<PathBuf> {
    let dir = mount.join("media").join("cars");
    let exact = dir.join(format!("{car}.zip"));
    if exact.is_file() {
        return Some(exact);
    }
    let want = format!("{car}.zip").to_lowercase();
    std::fs::read_dir(&dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase() == want) && p.is_file())
}

/// A zip's entries: lower-case name -> (CRC-32, size).
fn directory(z: &mut zip::ZipArchive<std::fs::File>) -> std::collections::HashMap<String, (u32, u64)> {
    let mut out = std::collections::HashMap::new();
    for i in 0..z.len() {
        if let Ok(f) = z.by_index_raw(i)
            && !f.is_dir()
            && let Ok(name) = f.name()
        {
            out.insert(name.replace('\\', "/").to_lowercase(), (f.crc32(), f.size()));
        }
    }
    out
}

/// One car of the pack (its zip, read from the release into `scratch`) -> its changed and new entries under `out/media/cars/<car>/`.
fn convert_car(car: &str, pack_zip: &Path, stock: &Path, out: &Path) -> Result<usize, ShimError> {
    let open = |p: &Path| -> Result<zip::ZipArchive<std::fs::File>, ShimError> {
        let f = std::fs::File::open(p).map_err(|e| err(&p.display().to_string(), e))?;
        zip::ZipArchive::new(f).map_err(|e| err(&p.display().to_string(), e))
    };
    let have = directory(&mut open(stock)?);
    let mut pack = open(pack_zip)?;
    let base = out.join("media").join("cars").join(car);
    let mut n = 0;
    for i in 0..pack.len() {
        let mut f = pack.by_index(i).map_err(|e| err(car, e))?;
        if f.is_dir() {
            continue;
        }
        let name = f.name().map_err(|e| err(car, e))?.replace('\\', "/");
        if have.get(&name.to_lowercase()) == Some(&(f.crc32(), f.size())) {
            continue; // the game's own file, unchanged
        }
        let parts = safe_parts(&name).ok_or_else(|| err(car, format!("the entry {name} has a path that is not allowed")))?;
        let target = join(&base, &parts);
        std::fs::create_dir_all(target.parent().unwrap()).map_err(|e| err(&target.display().to_string(), e))?;
        let mut w = std::fs::File::create(&target).map_err(|e| err(&target.display().to_string(), e))?;
        std::io::copy(&mut f, &mut w).map_err(|e| err(&target.display().to_string(), e))?;
        n += 1;
    }
    Ok(n)
}

/// Extra Options' list of its mods: `package` added at the end (a CRLF file, as Extra Options writes it, without a byte order mark). -> whether
/// it was added.
fn add_to_load_order(folder: &Path) -> Result<bool, ShimError> {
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
    let mut lines: Vec<String> = text.split('\n').filter(|l| !l.trim().is_empty()).map(str::to_string).collect();
    if lines.iter().any(|l| l.trim().eq_ignore_ascii_case(PACKAGE)) {
        return Ok(false);
    }
    lines.push(PACKAGE.into());
    let data: String = lines.iter().map(|l| format!("{l}{eol}")).collect();
    std::fs::create_dir_all(path.parent().unwrap())
        .and_then(|_| atomic_write(&path, data.as_bytes(), 0o644, false))
        .map_err(|e| err("mods\\Forza Horizon 2\\loadorder.txt", e))?;
    Ok(true)
}

fn mod_json() -> String {
    serde_json::to_string_pretty(&serde_json::json!({
        "format_version": 1,
        "id": "suderek22-policelightbars",
        "name": PACKAGE,
        "author": "suderek22",
        "version": POLICE_LIGHTBARS.version,
        "description": "Amber and blue roof lightbars on 31 cars (suderek22/FH2_Lightbars, MIT), installed by Encore for FH2MP.",
        "media": "media",
        "dependencies": []
    }))
    .unwrap()
        + "\n"
}

/// Installs the pinned release (`zip_path`, checked against the pin by the download) into the Azimuth folder `folder`, reading the stock cars
/// from the game's Mount folder `mount`. The package is built beside its place and swapped in whole; the DLL a player had is kept as
/// `PoliceLightbars.dll.before-fh2mp-setup`. -> what was done.
pub fn install(folder: &Path, mount: &Path, zip_path: &Path) -> Result<Did, ShimError> {
    let mut did = Did::new();
    let f = std::fs::File::open(zip_path).map_err(|e| err("the release", e))?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| err("the release", e))?;
    let dir = package_dir(folder);
    let work = dir.with_file_name(format!("{PACKAGE}.fh2mp-tmp"));
    let scratch = work.with_file_name(format!("{PACKAGE}.fh2mp-car.zip"));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| err(&work.display().to_string(), e))?;
    let mut dll = None;
    let (mut cars, mut files) = (0usize, 0usize);
    let result = (|| -> Result<(), ShimError> {
        for i in 0..z.len() {
            let mut e = z.by_index(i).map_err(|e| err("the release", e))?;
            let name = e.name().map_err(|x| err("the release", x))?.replace('\\', "/");
            if name == POLICE_LIGHTBARS.dll {
                let mut data = Vec::new();
                e.read_to_end(&mut data).map_err(|x| err(DLL, x))?;
                dll = Some(data);
            } else if let Some(file) = name.strip_prefix(CARS).filter(|f| f.to_lowercase().ends_with(".zip") && !f.contains('/')) {
                let car = &file[..file.len() - 4];
                let stock = stock_zip(mount, car).ok_or_else(|| {
                    err(
                        car,
                        format!(
                            "the game has no media\\cars\\{car}.zip in {} (is the game folder in Azimuth's settings right?)",
                            mount.display()
                        ),
                    )
                })?;
                let mut w = std::fs::File::create(&scratch).map_err(|x| err(&scratch.display().to_string(), x))?;
                std::io::copy(&mut e, &mut w).map_err(|x| err(car, x))?;
                w.flush().map_err(|x| err(car, x))?;
                drop(w);
                files += convert_car(car, &scratch, &stock, &work)?;
                cars += 1;
            } else if let Some(rel) = name.strip_prefix(STRINGS).filter(|r| !r.ends_with('/')) {
                let parts = safe_parts(rel).ok_or_else(|| err("the release", format!("the entry {name} has a path that is not allowed")))?;
                let target = join(&work.join("media").join("Stripped").join("StringTables"), &parts);
                std::fs::create_dir_all(target.parent().unwrap()).map_err(|x| err(&target.display().to_string(), x))?;
                let mut w = std::fs::File::create(&target).map_err(|x| err(&target.display().to_string(), x))?;
                std::io::copy(&mut e, &mut w).map_err(|x| err(&target.display().to_string(), x))?;
                files += 1;
            }
        }
        Ok(())
    })();
    let _ = std::fs::remove_file(&scratch);
    if let Err(e) = result {
        let _ = std::fs::remove_dir_all(&work);
        return Err(e);
    }
    let dll = dll.ok_or_else(|| err("the release", "it has no fh2-mods/PoliceLightbars.dll"))?;
    if encore_core::download::sha256_bytes(&dll) != POLICE_LIGHTBARS.dll_sha256 || cars != CAR_COUNT {
        let _ = std::fs::remove_dir_all(&work);
        return Err(err(
            "the release",
            format!("not the pinned build ({cars} cars, DLL {})", encore_core::download::sha256_bytes(&dll)),
        ));
    }
    let fail = |what: &str, e: std::io::Error| err(what, e);
    std::fs::write(work.join("mod.json"), mod_json()).map_err(|e| fail("mod.json", e))?;
    std::fs::write(work.join(MARKER), marker_text(cars, files)).map_err(|e| fail(MARKER, e))?;
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| fail(&dir.display().to_string(), e))?;
    }
    std::fs::rename(&work, &dir).map_err(|e| fail(&dir.display().to_string(), e))?;
    did.push(format!(
        "built mods\\Forza Horizon 2\\{PACKAGE} from the release: {cars} cars' changed files and the part makers' names ({files} files)"
    ));
    let target = folder.join(MODS_DIR).join(DLL);
    if std::fs::read(&target).ok().as_deref() != Some(dll.as_slice()) {
        if target.exists() {
            keep_copy(&target, ".before-fh2mp-setup").map_err(|e| fail(DLL, e))?;
        }
        std::fs::create_dir_all(target.parent().unwrap())
            .and_then(|_| atomic_write(&target, &dll, 0o755, true))
            .map_err(|e| fail(DLL, e))?;
        did.push(format!("installed fh2-mods\\{DLL}"));
    }
    if add_to_load_order(folder)? {
        did.push(format!("added {PACKAGE} to Extra Options' mod list"));
    }
    let own = folder.join("fh2-cars").join(PACKAGE);
    if own.is_dir() {
        let off = folder.join("fh2mp").join("fh2-cars-off");
        let mut dest = off.join(PACKAGE);
        let mut k = 2;
        while dest.exists() {
            dest = off.join(format!("{PACKAGE} ({k})"));
            k += 1;
        }
        std::fs::create_dir_all(&off)
            .and_then(|_| std::fs::rename(&own, &dest))
            .map_err(|e| fail("fh2-cars\\PoliceLightbars", e))?;
        did.push(format!(
            "moved your fh2-cars\\{PACKAGE} to {} (the Extra Options mod has the same files)",
            dest.display()
        ));
    }
    did.push(format!(
        "installed {} {} ({}, {}) from its release",
        POLICE_LIGHTBARS.name, POLICE_LIGHTBARS.version, POLICE_LIGHTBARS.author, POLICE_LIGHTBARS.license
    ));
    Ok(did)
}

/// Every online Play with the add-on installed: its "Load when playing online" on (it is marked offline-only; online FH2MP shares each
/// player's switch and shows the others' bars as their owners set them). A value the player set on the MODS tab is theirs: only the one the
/// launcher wrote last (`written`) is changed again. -> (the value written now, or `written` when left alone; a note, "" when nothing changed).
pub fn online(folder: &Path, written: &str) -> Result<(String, String), ShimError> {
    if !installed(folder) {
        return Ok((written.into(), String::new()));
    }
    let have = crate::addons::online_value(folder, DLL);
    if have.as_deref() == Some("1") {
        return Ok((if written == "1" { "1".into() } else { written.into() }, String::new()));
    }
    if have.is_none() || have.as_deref() == Some(written) {
        set_online_value(folder, DLL, "1")?;
        return Ok(("1".into(), format!("{PACKAGE} {} loads for online play", POLICE_LIGHTBARS.version)));
    }
    Ok((written.into(), String::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("encore-lightbars-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn zip_of(path: &Path, entries: &[(&str, &[u8])], stored: bool) {
        let mut w = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        let opts = zip::write::SimpleFileOptions::default().compression_method(if stored {
            zip::CompressionMethod::Stored
        } else {
            zip::CompressionMethod::Deflated
        });
        for (name, data) in entries {
            w.start_file(*name, opts).unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap();
    }

    #[test]
    fn paths_that_leave_the_folder_are_refused() {
        assert_eq!(
            safe_parts("scene/exterior/lightbars/a.modelbin"),
            Some(vec!["scene", "exterior", "lightbars", "a.modelbin"])
        );
        for bad in ["../x", "a/../../x", "/x", "\\x", "C:/x", "a/./b", ""] {
            assert!(safe_parts(bad).is_none(), "{bad}");
        }
    }

    /// A car's changed and new entries go to its override folder, the game's own unchanged ones do not; a name differing only in case is
    /// the same file.
    #[test]
    fn a_car_keeps_only_what_the_pack_changed() {
        let d = tmp("car");
        let stock = d.join("stock.zip");
        let pack = d.join("pack.zip");
        zip_of(
            &stock,
            &[
                ("Lights.bin", b"stock lights"),
                ("scene/Exterior/Hood/hood_a.modelbin", b"hood"),
                ("ALF_4C_14.carbin", b"carbin"),
            ],
            false,
        );
        zip_of(
            &pack,
            &[
                ("Lights.bin", b"lights with the bar"),
                ("scene/exterior/hood/hood_a.modelbin", b"hood"),
                ("ALF_4C_14.carbin", b"carbin with two hoods"),
                ("scene/exterior/lightbars/lightbar_amber_modern_a.modelbin", b"bar"),
            ],
            true,
        );
        let n = convert_car("ALF_4C_14", &pack, &stock, &d.join("out")).unwrap();
        let car = d.join("out/media/cars/ALF_4C_14");
        assert_eq!(n, 3);
        assert_eq!(std::fs::read(car.join("Lights.bin")).unwrap(), b"lights with the bar");
        assert_eq!(std::fs::read(car.join("ALF_4C_14.carbin")).unwrap(), b"carbin with two hoods");
        assert_eq!(
            std::fs::read(car.join("scene/exterior/lightbars/lightbar_amber_modern_a.modelbin")).unwrap(),
            b"bar"
        );
        assert!(
            !car.join("scene/exterior/hood/hood_a.modelbin").exists(),
            "an unchanged stock file was copied"
        );
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn the_load_order_gets_the_package_once() {
        let az = tmp("order");
        std::fs::create_dir_all(az.join(EXTRA_MODS_DIR)).unwrap();
        std::fs::write(
            az.join(EXTRA_MODS_DIR).join("loadorder.txt"),
            b"\xef\xbb\xbfBody Type Two\r\nAvatar Driver\r\n",
        )
        .unwrap();
        assert!(add_to_load_order(&az).unwrap());
        assert!(!add_to_load_order(&az).unwrap());
        assert_eq!(
            std::fs::read(az.join(EXTRA_MODS_DIR).join("loadorder.txt")).unwrap(),
            b"Body Type Two\r\nAvatar Driver\r\nPoliceLightbars\r\n"
        );
        std::fs::remove_dir_all(&az).ok();
    }

    /// A release laid out as 0.2.2's (one car) is refused: the pin is 31 cars and its DLL, so nothing is left behind.
    #[test]
    fn a_release_that_is_not_the_pin_leaves_nothing() {
        let d = tmp("notpin");
        let (az, mount) = (d.join("az"), d.join("Mount"));
        std::fs::create_dir_all(mount.join("media/cars")).unwrap();
        zip_of(&mount.join("media/cars/ALF_4C_14.zip"), &[("Lights.bin", b"stock")], false);
        let car = d.join("car.zip");
        zip_of(&car, &[("Lights.bin", b"bar")], true);
        let car_bytes = std::fs::read(&car).unwrap();
        let release = d.join("release.zip");
        zip_of(
            &release,
            &[
                ("fh2-cars/PoliceLightbars/media/cars/ALF_4C_14.zip", &car_bytes),
                (
                    "fh2-cars/PoliceLightbars/media/Stripped/StringTables/EN/List_PartManufacturer.str",
                    b"names",
                ),
                ("fh2-mods/PoliceLightbars.dll", b"MZ not the build"),
            ],
            true,
        );
        assert!(install(&az, &mount, &release).is_err());
        assert!(!package_dir(&az).exists() && !az.join(MODS_DIR).join(DLL).exists() && !installed(&az));
        assert!(!package_dir(&az).with_file_name("PoliceLightbars.fh2mp-tmp").exists());
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_missing_stock_car_is_named() {
        let d = tmp("nostock");
        let release = d.join("release.zip");
        let car = d.join("car.zip");
        zip_of(&car, &[("Lights.bin", b"bar")], true);
        zip_of(
            &release,
            &[("fh2-cars/PoliceLightbars/media/cars/ALF_4C_14.zip", &std::fs::read(&car).unwrap())],
            true,
        );
        let e = install(&d.join("az"), &d.join("Mount"), &release).unwrap_err().0;
        assert!(e.contains("media\\cars\\ALF_4C_14.zip"), "{e}");
        std::fs::remove_dir_all(&d).ok();
    }

    /// The real release against the real game, where this PC has both (S:\DevCache\tmp\lightbars-0.2.2, the game in S:\Forza\Games): all 31
    /// cars, the DLL, the online line; skipped elsewhere.
    #[test]
    fn the_pinned_release_installs() {
        let release = Path::new("S:/DevCache/tmp/lightbars-0.2.2/zip/PoliceLightbars-v0.2.2.zip");
        let mount = Path::new("S:/Forza/Games/ForzaHorizon2/Mount");
        if !release.is_file() || !mount.join("media/cars/ALF_4C_14.zip").is_file() {
            eprintln!("skipped: no release or game here");
            return;
        }
        let az = tmp("real");
        std::fs::create_dir_all(az.join("fh2-cars/PoliceLightbars/media")).unwrap();
        let did = install(&az, mount, release).unwrap();
        assert!(installed(&az), "{did:?}");
        let marker = std::fs::read_to_string(package_dir(&az).join(MARKER)).unwrap();
        assert!(marker.starts_with("PoliceLightbars 0.2.2\n31 cars, "), "{marker}");
        let pkg = package_dir(&az);
        assert!(pkg.join("media/cars/ALF_4C_14/ALF_4C_14.carbin").is_file() || pkg.join("media/cars/ALF_4C_14").read_dir().unwrap().count() > 0);
        assert!(pkg.join("media/Stripped/StringTables/EN/List_PartManufacturer.str").is_file());
        assert!(az.join("fh2mp/fh2-cars-off/PoliceLightbars").is_dir() && !az.join("fh2-cars/PoliceLightbars").exists());
        assert_eq!(online(&az, "").unwrap().0, "1");
        assert_eq!(crate::addons::online_value(&az, DLL).as_deref(), Some("1"));
        crate::addons::set_online_value(&az, DLL, "0").unwrap(); // the player turned it off on the MODS tab
        assert_eq!(online(&az, "1").unwrap(), ("1".to_string(), String::new()), "theirs to change");
        eprintln!("{marker}");
        std::fs::remove_dir_all(&az).ok();
    }
}
