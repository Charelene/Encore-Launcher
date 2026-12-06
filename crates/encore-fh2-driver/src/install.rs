//! The built package put into an Azimuth folder with FH2 Extra Options 0.6.x's layout, and selected as the Player
//! Character (a port of avd/install.go, itself after FH2-BodyTypeTwo's port/install.py; the selection is new):
//!
//!   <azimuth>\mods\Forza Horizon 2\Avatar Driver\   the package (listed last in that folder's loadorder.txt)
//!   <azimuth>\fh2-mods\AvatarDriver.dll, .cars, .rig the FH2 Mod Platform mod and its lists
//!   <azimuth>\FH2_ExtraOptions.dat                  field 37, Extra Options' Player Character: the DriverModels Id
//!
//! The first change of loadorder.txt and of the options file keeps the file as it was (`<file>.bak-avatardriver`, or
//! `<file>.made-avatardriver` when there was none); uninstall puts it back byte for byte when nothing else in it has
//! changed since (else takes out only the package's line and Player Character), and removes those copies.
//!
//! Extra Options 0.6.1 keeps its in-game options in FH2_ExtraOptions.dat beside winmm.dll: "FHD2", u32 version
//! (21), then 42 u32 fields (0xb0 bytes; the loader at 0x180012c30 takes versions 1..21 and their sizes from the
//! table at 0x1800928e0). The field names are the property table at 0x180093090 (field 37 "PlayerCharacter"),
//! read through 0x180013200; the Player Character code (0x180024b80) looks the value up as a DriverModels Id in
//! the list it reads with "SELECT Id,MediaName FROM DriverModels WHERE Id>0" (0 = the game's own driver; the
//! validator 0x1800130b0 takes any value). EO merges package rows with "id_conflicts": "nearest" (the nearest free
//! Id, +1, -1, +2, ... 0x18002d36a), so the package takes an Id no other enabled package inserts and FH2's base
//! table (0 default, 1 stig) lacks, and that Id is what gets selected. Read off a copy of EO 0.6.1's winmm.dll
//! (strings and disassembly) and the user's own .dat (12, Body Type Two's Female07) and merged database.
//!
//! Nothing is written while that folder's azimuth.exe runs, and nothing starts or stops the game.

use std::path::{Path, PathBuf};

use crate::package::{Built, CAR_LIST, DRIVER_ID, MEDIA_NAME, PKG_NAME, RIG_LIST, database_json};

pub const DLL_NAME: &str = "AvatarDriver.dll";
pub const DAT: &str = "FH2_ExtraOptions.dat";
/// The options file version Extra Options 0.6.1 writes and this module reads.
pub const DAT_VERSION: u32 = 21;
const DAT_SIZE: usize = 0xb0;
const FIELD_PLAYER_CHARACTER: usize = 37;
/// FH2's own DriverModels rows (gamedbRC.slt of 1.0.0.64): 0 default, 1 stig.
const BASE_IDS: [i64; 2] = [0, 1];
/// Extra Options 0.6.1's defaults for its 42 fields (the .dat it writes before the player changes anything).
const DAT_DEFAULTS: [u32; 42] = [
    1, 35, 70, 80, 70, 55, 65, 97, 116, 96, 132, 96, 0, 0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 100, 1, 1, 0, 0, 1, 0, 1, 1, 0, 0,
];

pub struct Folder {
    pub azimuth: PathBuf,
}

impl Folder {
    fn mods(&self) -> PathBuf {
        self.azimuth.join("mods").join("Forza Horizon 2")
    }
    fn fh2mods(&self) -> PathBuf {
        self.azimuth.join("fh2-mods")
    }
    fn order(&self) -> PathBuf {
        self.mods().join("loadorder.txt")
    }
    fn dest(&self) -> PathBuf {
        self.mods().join(PKG_NAME)
    }
}

/// Whether an azimuth.exe from `azimuth` runs (one whose folder this PC will not say counts as running).
#[cfg(windows)]
pub fn game_running(azimuth: &Path) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    let want = canon(&azimuth.join("azimuth.exe"));
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return true;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut found = false;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            let name = String::from_utf16_lossy(&e.szExeFile[..n]);
            if name.eq_ignore_ascii_case("azimuth.exe") {
                let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, e.th32ProcessID);
                if h.is_null() {
                    found = true;
                } else {
                    let mut buf = [0u16; 1024];
                    let mut len = buf.len() as u32;
                    let got = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0;
                    CloseHandle(h);
                    if !got || canon(Path::new(&String::from_utf16_lossy(&buf[..len as usize]))) == want {
                        found = true;
                    }
                }
            }
            if found {
                break;
            }
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
        found
    }
}

/// Under Wine the process's own path is a Windows one: any azimuth.exe counts.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn game_running(_azimuth: &Path) -> bool {
    let Ok(rd) = std::fs::read_dir("/proc") else { return false };
    for e in rd.flatten() {
        if let Ok(c) = std::fs::read(e.path().join("cmdline")) {
            if c.split(|&b| b == 0)
                .any(|a| String::from_utf8_lossy(a).to_lowercase().ends_with("azimuth.exe"))
            {
                return true;
            }
        }
    }
    false
}

/// macOS has no /proc: any azimuth.exe in ps's command lines (CrossOver's wine runs it), as encore-core launch.rs reads them. When ps
/// cannot be run, the game counts as running: nothing is written under it.
#[cfg(target_os = "macos")]
pub fn game_running(_azimuth: &Path) -> bool {
    let Ok(out) = std::process::Command::new("/bin/ps").args(["-axww", "-o", "args="]).output() else {
        return true;
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .any(|l| l.to_lowercase().split(' ').any(|a| a.ends_with("azimuth.exe")))
}

#[cfg(windows)]
fn canon(p: &Path) -> String {
    std::fs::canonicalize(p)
        .unwrap_or_else(|_| p.to_path_buf())
        .to_string_lossy()
        .to_lowercase()
}

/// loadorder.txt's lines and line ending (Extra Options writes CRLF; a UTF-8 BOM is dropped).
fn read_order(path: &Path) -> (Vec<String>, &'static str) {
    let Ok(raw) = std::fs::read(path) else { return (Vec::new(), "\r\n") };
    let eol = if raw.contains(&b'\n') && !raw.windows(2).any(|w| w == b"\r\n") {
        "\n"
    } else {
        "\r\n"
    };
    let raw = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw);
    let text = String::from_utf8_lossy(raw).replace("\r\n", "\n");
    (text.split('\n').filter(|l| !l.trim().is_empty()).map(|l| l.to_string()).collect(), eol)
}

/// `data` to `path` through `<path>.avatardriver-tmp<pid>-<n>` (the whole name kept: foo.txt and foo.dat have temporary files of their
/// own), on disk before the rename, and the temporary file gone when anything fails.
fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    use std::io::Write;
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".avatardriver-tmp{}-{n}", std::process::id()));
    let tmp = std::path::PathBuf::from(name);
    let r = std::fs::File::create(&tmp)
        .and_then(|mut f| f.write_all(data).and_then(|()| f.sync_all()))
        .map_err(|e| format!("{}: {e}", tmp.display()))
        .and_then(|()| std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display())));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// The DriverModels Ids the other packages of the load order insert.
fn ids_in_use(f: &Folder, order: &[String]) -> Vec<i64> {
    let mut out = BASE_IDS.to_vec();
    for name in order {
        if name.trim() == PKG_NAME {
            continue;
        }
        let Ok(raw) = std::fs::read(f.mods().join(name.trim()).join("database.json")) else {
            continue;
        };
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&raw) else {
            continue;
        };
        if let Some(rows) = v.pointer("/tables/DriverModels/insert").and_then(|r| r.as_array()) {
            out.extend(rows.iter().filter_map(|r| r.get("Id").and_then(|i| i.as_i64())));
        }
    }
    out
}

/// The .dat's 42 fields, if it is the layout Extra Options 0.6.1 writes; None when there is none yet.
fn read_dat(path: &Path) -> Result<Option<Vec<u32>>, String> {
    let Ok(raw) = std::fs::read(path) else { return Ok(None) };
    if raw.len() != DAT_SIZE || &raw[..4] != b"FHD2" {
        return Err(format!("{}: not an Extra Options 0.6 options file", path.display()));
    }
    let v = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
    if v != DAT_VERSION {
        return Err(format!("{}: options file version {v}, not {DAT_VERSION}", path.display()));
    }
    Ok(Some(
        (0..42)
            .map(|i| u32::from_le_bytes(raw[8 + 4 * i..12 + 4 * i].try_into().unwrap()))
            .collect(),
    ))
}

fn write_dat(path: &Path, fields: &[u32]) -> Result<(), String> {
    let mut out = b"FHD2".to_vec();
    out.extend_from_slice(&DAT_VERSION.to_le_bytes());
    for v in fields {
        out.extend_from_slice(&v.to_le_bytes());
    }
    write_atomic(path, &out)
}

/// The copy a file's first change keeps (`<file>.bak-avatardriver`), or the mark that there was no file (`<file>.made-avatardriver`).
fn bak_of(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(".bak-avatardriver");
    PathBuf::from(s)
}

fn made_of(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(".made-avatardriver");
    PathBuf::from(s)
}

/// Before the first change of `p`: a copy of it, or the mark that it was not there.
fn keep_before(p: &Path) -> Result<(), String> {
    let (bak, made) = (bak_of(p), made_of(p));
    if bak.exists() || made.exists() {
        return Ok(());
    }
    if p.exists() {
        std::fs::copy(p, &bak).map(|_| ()).map_err(|e| format!("{}: {e}", bak.display()))
    } else {
        std::fs::write(&made, b"").map_err(|e| format!("{}: {e}", made.display()))
    }
}

/// The version of Extra Options' options file in an Azimuth folder: None when there is none, Some(0) when it is not one at all.
pub fn dat_version(azimuth: &Path) -> Option<u32> {
    let raw = std::fs::read(azimuth.join(DAT)).ok()?;
    if raw.len() < 8 || &raw[..4] != b"FHD2" {
        return Some(0);
    }
    Some(u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]))
}

/// The Player Character Extra Options will start with (0: the game's own driver), if its options file says.
pub fn selected(azimuth: &Path) -> Result<Option<u32>, String> {
    Ok(read_dat(&azimuth.join(DAT))?.map(|f| f[FIELD_PLAYER_CHARACTER]))
}

/// Extra Options' Player Character set to DriverModels Id `id` (the options file made with EO's defaults when there
/// is none; the first change keeps the old file as FH2_ExtraOptions.dat.bak-avatardriver, or marks that there was none).
pub fn select(azimuth: &Path, id: u32) -> Result<(), String> {
    if game_running(azimuth) {
        return Err(format!("azimuth.exe from {} is running; close the game first", azimuth.display()));
    }
    let path = azimuth.join(DAT);
    let mut fields = read_dat(&path)?.unwrap_or_else(|| DAT_DEFAULTS.to_vec());
    keep_before(&path)?;
    fields[FIELD_PLAYER_CHARACTER] = id;
    write_dat(&path, &fields)
}

pub struct Installed {
    pub dest: PathBuf,
    pub id: i64,
    pub order: Vec<String>,
    /// Whether Extra Options' Player Character was set to it.
    pub selected: bool,
}

/// The built package (and `dll`, AvatarDriver.dll's bytes) into an Azimuth folder; with `select`, the driver chosen as Extra Options'
/// Player Character too (the caller has checked that the folder's Extra Options reads the options file as this module writes it).
pub fn install(azimuth: &Path, built: &Built, dll: &[u8], select_it: bool) -> Result<Installed, String> {
    let f = Folder {
        azimuth: azimuth.to_path_buf(),
    };
    if !azimuth.join("winmm.dll").exists() {
        return Err(format!("{}: no Extra Options (winmm.dll)", azimuth.display()));
    }
    if !f.mods().is_dir() {
        return Err(format!("{}: no mods\\Forza Horizon 2 folder (Extra Options 0.6)", azimuth.display()));
    }
    if !f.fh2mods().is_dir() {
        return Err(format!(
            "{}: no fh2-mods folder (the FH2 Mod Platform); the avatar needs {DLL_NAME}",
            azimuth.display()
        ));
    }
    if game_running(azimuth) {
        return Err(format!("azimuth.exe from {} is running; close the game first", azimuth.display()));
    }
    let dat = azimuth.join(DAT);
    if select_it {
        read_dat(&dat)?; // refuse before writing anything if the options file is not one we can set
    }
    let (order, eol) = read_order(&f.order());
    keep_before(&f.order())?;
    let mut kept: Vec<String> = order.into_iter().filter(|l| l.trim() != PKG_NAME).collect();
    let used = ids_in_use(&f, &kept);
    let mut id = DRIVER_ID;
    while used.contains(&id) {
        id += 1;
    }
    let dest = f.dest();
    if dest.exists() {
        std::fs::remove_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    }
    for (rel, data) in &built.files {
        let p = dest.join(rel);
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        let data = if rel == "database.json" && id != DRIVER_ID {
            database_json(id).into_bytes()
        } else {
            data.clone()
        };
        std::fs::write(&p, data).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    // the lists live in fh2-mods, where the DLL reads them
    write_atomic(&f.fh2mods().join(CAR_LIST), built.cars.as_bytes())?;
    write_atomic(&f.fh2mods().join(RIG_LIST), built.rig.as_bytes())?;
    write_atomic(&f.fh2mods().join(DLL_NAME), dll)?;
    kept.push(PKG_NAME.to_string());
    let text: String = kept.iter().map(|l| format!("{l}{eol}")).collect();
    write_atomic(&f.order(), text.as_bytes())?;
    if select_it {
        select(azimuth, id as u32)?;
    }
    Ok(Installed {
        dest,
        id,
        order: kept,
        selected: select_it,
    })
}

/// The package, its lists and the DLL out of an Azimuth folder; the Player Character back to what it was before
/// (or the game's own driver) when it is still ours.
pub fn uninstall(azimuth: &Path) -> Result<(), String> {
    let f = Folder {
        azimuth: azimuth.to_path_buf(),
    };
    if game_running(azimuth) {
        return Err(format!("azimuth.exe from {} is running; close the game first", azimuth.display()));
    }
    let ours: Option<i64> = std::fs::read(f.dest().join("database.json"))
        .ok()
        .and_then(|raw| serde_json::from_slice::<serde_json::Value>(&raw).ok())
        .and_then(|v| v.pointer("/tables/DriverModels/insert/0/Id").and_then(|i| i.as_i64()));
    if f.dest().exists() {
        std::fs::remove_dir_all(f.dest()).map_err(|e| format!("{}: {e}", f.dest().display()))?;
    }
    for name in [DLL_NAME, CAR_LIST, RIG_LIST] {
        let p = f.fh2mods().join(name);
        if p.exists() {
            std::fs::remove_file(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        }
    }
    // loadorder.txt as it was when nothing else in it changed since (else without the package's line), or gone when it was not there
    if f.order().exists() {
        let (order, eol) = read_order(&f.order());
        let kept: Vec<String> = order.into_iter().filter(|l| l.trim() != PKG_NAME).collect();
        let bak = bak_of(&f.order());
        let before: Option<Vec<String>> = bak
            .is_file()
            .then(|| read_order(&bak).0.into_iter().filter(|l| l.trim() != PKG_NAME).collect());
        if before.as_ref() == Some(&kept) {
            write_atomic(&f.order(), &std::fs::read(&bak).map_err(|e| format!("{}: {e}", bak.display()))?)?;
        } else if kept.is_empty() && made_of(&f.order()).exists() {
            std::fs::remove_file(f.order()).map_err(|e| format!("{}: {e}", f.order().display()))?;
        } else {
            let text: String = kept.iter().map(|l| format!("{l}{eol}")).collect();
            write_atomic(&f.order(), text.as_bytes())?;
        }
    }
    // the options file the same way, when its Player Character is still ours; the Player Character back to what it was (or the game's own)
    let dat = azimuth.join(DAT);
    if let (Some(id), Ok(Some(mut fields))) = (ours, read_dat(&dat)) {
        if fields[FIELD_PLAYER_CHARACTER] as i64 == id {
            let bak = bak_of(&dat);
            let before = read_dat(&bak).ok().flatten();
            fields[FIELD_PLAYER_CHARACTER] = before
                .as_ref()
                .map(|b| b[FIELD_PLAYER_CHARACTER])
                .filter(|&v| v as i64 != id)
                .unwrap_or(0);
            if before.as_ref() == Some(&fields) {
                write_atomic(&dat, &std::fs::read(&bak).map_err(|e| format!("{}: {e}", bak.display()))?)?;
            } else if before.is_none() && made_of(&dat).exists() && fields == DAT_DEFAULTS {
                std::fs::remove_file(&dat).map_err(|e| format!("{}: {e}", dat.display()))?;
            } else {
                write_dat(&dat, &fields)?;
            }
        }
    }
    for p in [f.order(), dat] {
        let _ = std::fs::remove_file(bak_of(&p));
        let _ = std::fs::remove_file(made_of(&p));
    }
    let _ = MEDIA_NAME;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn layout(dir: &Path, dat: Option<&[u32]>) {
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir.join("mods").join("Forza Horizon 2").join("Body Type Two")).unwrap();
        std::fs::create_dir_all(dir.join("fh2-mods")).unwrap();
        std::fs::write(dir.join("winmm.dll"), b"").unwrap();
        std::fs::write(dir.join("mods").join("Forza Horizon 2").join("loadorder.txt"), b"Body Type Two\r\n").unwrap();
        std::fs::write(
            dir.join("mods").join("Forza Horizon 2").join("Body Type Two").join("database.json"),
            br#"{"tables": {"DriverModels": {"insert": [{"Id": 10, "MediaName": "Female02"}, {"Id": 13, "MediaName": "X"}]}}}"#,
        )
        .unwrap();
        if let Some(f) = dat {
            write_dat(&dir.join(DAT), f).unwrap();
        }
    }

    fn built() -> Built {
        let mut files = BTreeMap::new();
        files.insert("mod.json".to_string(), manifest_bytes());
        files.insert("database.json".to_string(), database_json(DRIVER_ID).into_bytes());
        files.insert("media/drivers/Avatar.zip".to_string(), vec![0u8; 22]);
        Built {
            files,
            cars: "driver Avatar\n".into(),
            rig: "end\n".into(),
            table: crate::cars::CarTable {
                rows: Vec::new(),
                sets: Default::default(),
            },
            textures: 0,
        }
    }

    fn manifest_bytes() -> Vec<u8> {
        crate::package::manifest_json().into_bytes()
    }

    #[test]
    fn install_selects_a_free_id_and_uninstall_gives_the_choice_back() {
        let dir = std::env::temp_dir().join("encore-fh2-driver-install-test");
        let mut before = DAT_DEFAULTS.to_vec();
        before[FIELD_PLAYER_CHARACTER] = 10;
        layout(&dir, Some(&before));
        let r = install(&dir, &built(), b"MZ", true).unwrap();
        assert_eq!(r.id, 14, "13 is taken by another package");
        assert_eq!(selected(&dir).unwrap(), Some(14));
        let order = std::fs::read_to_string(dir.join("mods").join("Forza Horizon 2").join("loadorder.txt")).unwrap();
        assert_eq!(order, "Body Type Two\r\nAvatar Driver\r\n");
        assert!(dir.join("fh2-mods").join(DLL_NAME).exists() && dir.join("fh2-mods").join(CAR_LIST).exists());
        let db = std::fs::read_to_string(r.dest.join("database.json")).unwrap();
        assert!(db.contains("\"Id\": 14,"));
        uninstall(&dir).unwrap();
        assert_eq!(selected(&dir).unwrap(), Some(10));
        assert_eq!(
            std::fs::read_to_string(dir.join("mods").join("Forza Horizon 2").join("loadorder.txt")).unwrap(),
            "Body Type Two\r\n"
        );
        assert!(!r.dest.exists() && !dir.join("fh2-mods").join(DLL_NAME).exists());
        // without an options file yet: one with Extra Options' defaults and the avatar chosen
        layout(&dir, None);
        install(&dir, &built(), b"MZ", true).unwrap();
        let mut want = DAT_DEFAULTS.to_vec();
        want[FIELD_PLAYER_CHARACTER] = 14;
        assert_eq!(read_dat(&dir.join(DAT)).unwrap().unwrap(), want);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
        fn walk(root: &Path, d: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    out.insert(format!("{}/", p.strip_prefix(root).unwrap().display()), Vec::new());
                    walk(root, &p, out);
                } else {
                    out.insert(p.strip_prefix(root).unwrap().display().to_string(), std::fs::read(&p).unwrap());
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(dir, dir, &mut out);
        out
    }

    #[test]
    fn uninstall_puts_the_folder_back_byte_for_byte() {
        let dir = std::env::temp_dir().join("encore-fh2-driver-install-test3");
        let order = dir.join("mods").join("Forza Horizon 2").join("loadorder.txt");
        // a load order with a BOM and no line end after its last line, an options file of the player's
        let mut mine = DAT_DEFAULTS.to_vec();
        mine[FIELD_PLAYER_CHARACTER] = 10;
        layout(&dir, Some(&mine));
        std::fs::write(&order, b"\xef\xbb\xbfBody Type Two").unwrap();
        let before = tree(&dir);
        install(&dir, &built(), b"MZ", true).unwrap();
        install(&dir, &built(), b"MZ", true).unwrap(); // a second Save
        assert_ne!(tree(&dir), before);
        uninstall(&dir).unwrap();
        assert_eq!(tree(&dir), before);
        // no options file and no load order before: neither after
        layout(&dir, None);
        std::fs::remove_file(&order).unwrap();
        let before = tree(&dir);
        install(&dir, &built(), b"MZ", true).unwrap();
        assert!(order.is_file() && dir.join(DAT).is_file());
        uninstall(&dir).unwrap();
        assert_eq!(tree(&dir), before);
        // installed without choosing it: the options file is not touched, then or after
        layout(&dir, Some(&mine));
        let before = tree(&dir);
        let r = install(&dir, &built(), b"MZ", false).unwrap();
        assert!(!r.selected);
        assert_eq!(std::fs::read(dir.join(DAT)).unwrap(), before[DAT]);
        uninstall(&dir).unwrap();
        assert_eq!(tree(&dir), before);
        // the player's own changes since stay: only the package's line and Player Character go
        layout(&dir, Some(&mine));
        install(&dir, &built(), b"MZ", true).unwrap();
        std::fs::write(&order, b"Body Type Two\r\nAvatar Driver\r\nOther\r\n").unwrap();
        let mut theirs = read_dat(&dir.join(DAT)).unwrap().unwrap();
        theirs[3] = 99;
        write_dat(&dir.join(DAT), &theirs).unwrap();
        uninstall(&dir).unwrap();
        assert_eq!(std::fs::read_to_string(&order).unwrap(), "Body Type Two\r\nOther\r\n");
        theirs[FIELD_PLAYER_CHARACTER] = 10;
        assert_eq!(read_dat(&dir.join(DAT)).unwrap().unwrap(), theirs);
        assert!(!bak_of(&order).exists() && !bak_of(&dir.join(DAT)).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_options_file_of_another_layout_is_left_alone() {
        let dir = std::env::temp_dir().join("encore-fh2-driver-install-test2");
        layout(&dir, None);
        std::fs::write(dir.join(DAT), b"FHD2\x14\0\0\0").unwrap();
        assert!(install(&dir, &built(), b"MZ", true).is_err());
        assert!(!dir.join("mods").join("Forza Horizon 2").join(PKG_NAME).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
