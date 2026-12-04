//! The car database the server plays with (native/internal/gamedbsync; launcher/fh2mp_launcher/gamedb.py): checked at every start and
//! downloaded when the player's copy differs.
//!
//! The launcher keeps it in `<Azimuth>/fh2mp/gamedbRC.slt`. The shim copies it to `<Mount>/mediaoverride/Stripped/gamedbRC.slt` once every
//! FH2 Mod Platform mod has started, so the game reads exactly the server's copy. Extra Options loads mediaoverride before mediapc and the
//! original media (`[Files] EnableMediaOverrides`), so a car pack that replaced the database does not change what the game reads online.
//! Without Extra Options (or with its overrides off) the copy would be ignored, so Play is refused.

use std::collections::BTreeMap;

use std::path::{Path, PathBuf};

use encore_core::api::Api;
use encore_core::download::{sha256_bytes, sha256_file};
use encore_core::paths::atomic_write;
use serde_json::Value;

use crate::extra::{EXTRA_INI, EXTRA_MODS_DIR, EXTRA_MODS_RESERVED};

pub const DATA_DIR: &str = "fh2mp";
pub const LOCAL: &str = "gamedbRC.slt";
/// The shim's list of its copies in mediaoverride ("size date", newest last).
pub const PLACED: &str = "gamedb-placed.txt";
/// The server database's parts and stock cars, for a game that keeps its own car packs.
pub const BASE_PARTS: &str = "base-parts.txt";
pub const MAX_SIZE: u64 = 64 * 1024 * 1024;
pub const STANDIN_CANDIDATES: usize = 5;
/// The part tables (after List_Upgrade) in CarPartSlotTable order, as the shim's picker check reads them (shim/src/picker_pi.inc).
pub const PART_TABLES: [&str; 42] = [
    "Engine",
    "Drivetrain",
    "CarBody",
    "Motor",
    "Brakes",
    "SpringDamper",
    "AntiSwayFront",
    "AntiSwayRear",
    "TireCompound",
    "RearWing",
    "RimSizeFront",
    "RimSizeRear",
    "EngineCamshaft",
    "EngineValves",
    "EngineDisplacement",
    "EnginePistonsCompression",
    "EngineFuelSystem",
    "EngineIgnition",
    "EngineExhaust",
    "EngineIntake",
    "EngineFlywheel",
    "EngineManifold",
    "EngineRestrictorPlate",
    "EngineOilCooling",
    "EngineTurboSingle",
    "EngineTurboTwin",
    "EngineCSC",
    "EngineDSC",
    "EngineIntercooler",
    "DrivetrainClutch",
    "DrivetrainTransmission",
    "DrivetrainDriveline",
    "DrivetrainDifferential",
    "CarBodyFrontBumper",
    "CarBodyRearBumper",
    "CarBodyHood",
    "CarBodySideSkirt",
    "CarBodyTireWidthFront",
    "CarBodyTireWidthRear",
    "CarBodyWeight",
    "CarBodyChassisStiffness",
    "MotorParts",
];

#[derive(Debug, PartialEq)]
pub struct GameDbError(pub String);

impl std::fmt::Display for GameDbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for GameDbError {}

fn local(folder: &Path) -> PathBuf {
    folder.join(DATA_DIR).join(LOCAL)
}

/// The synced database as the shim's session names it: relative to the Azimuth folder.
pub fn session_path() -> String {
    format!("{DATA_DIR}\\{LOCAL}")
}

/// Turns EnableMediaOverrides on in the Extra Options settings. -> true when it changed.
pub fn ensure_media_overrides(folder: &Path) -> Result<bool, GameDbError> {
    let path = folder.join(EXTRA_INI);
    let raw = std::fs::read(&path).map_err(|_| {
        GameDbError(format!(
            "FH2 Extra Options {} is not installed in your Azimuth folder (its FH2_ExtraOptions.ini is missing). Turn on FH2 Extra Options in Settings > Forza Horizon 2 and press Play, or copy the files from the Azimuth folder of its release into yours.",
            crate::pins::EXTRA_OPTIONS.version
        ))
    })?;
    let text = String::from_utf8_lossy(&raw).into_owned();
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let key = regex::Regex::new(r"(?m)^[ \t]*EnableMediaOverrides[ \t]*=[ \t]*([^\r\n]*?)[ \t]*\r?$").unwrap();
    let new = if let Some(c) = key.captures(&text) {
        let v = c.get(1).unwrap();
        if v.as_str() == "1" {
            return Ok(false);
        }
        format!("{}1{}", &text[..v.start()], &text[v.end()..])
    } else if let Some(m) = regex::Regex::new(r"(?m)^\[Files\][ \t]*(\r?)$").unwrap().captures(&text) {
        let whole = m.get(0).unwrap();
        let cr = m.get(1).unwrap().as_str();
        let head = &text[whole.start()..whole.end() - cr.len()];
        format!("{}{head}{nl}EnableMediaOverrides=1{cr}{}", &text[..whole.start()], &text[whole.end()..])
    } else {
        format!("{}{nl}{nl}[Files]{nl}EnableMediaOverrides=1{nl}", text.trim_end_matches(['\r', '\n']))
    };
    atomic_write(&path, new.as_bytes(), 0o644, false).map_err(|e| GameDbError(format!("Couldn't write the Extra Options settings: {e}")))?;
    Ok(true)
}

/// Makes `<Azimuth>/fh2mp/gamedbRC.slt` the database `m` (the server's /v1/gamedb answer) describes. -> a short note, "" when it already is.
/// An error means Play must not go on with another database.
pub fn sync(api: &Api, token: &str, m: &Value, folder: &Path) -> Result<String, GameDbError> {
    let want = m["sha256"].as_str().unwrap_or("").to_lowercase();
    let size = m["size"].as_u64().unwrap_or(0);
    let path = m["path"].as_str().unwrap_or("");
    if want.len() != 64 || !want.chars().all(|c| c.is_ascii_hexdigit()) || !(1..=MAX_SIZE).contains(&size) || !path.starts_with("/v1/gamedb/") {
        return Err(GameDbError("The server's car database description is not valid.".into()));
    }
    if !folder.is_dir() {
        return Err(GameDbError("Choose your Azimuth folder first.".into()));
    }
    let target = local(folder);
    if sha256_file(&target).ok().as_deref() == Some(want.as_str()) {
        return Ok(String::new());
    }
    let blob = api
        .gamedb_download(token, path, MAX_SIZE)
        .map_err(|e| GameDbError(format!("Couldn't get the car database: {}", encore_core::api::friendly(&e))))?;
    let data = unxz(&blob, size).ok_or_else(|| GameDbError("The car database download was damaged. Press Play to try again.".into()))?;
    if data.len() as u64 != size || sha256_bytes(&data) != want {
        return Err(GameDbError("The car database download was damaged. Press Play to try again.".into()));
    }
    std::fs::create_dir_all(target.parent().unwrap()).map_err(|e| GameDbError(format!("Couldn't write the car database: {e}")))?;
    remember_copy(folder);
    atomic_write(&target, &data, 0o644, false).map_err(|e| GameDbError(format!("Couldn't write the car database: {e}")))?;
    Ok("car database updated".into())
}

/// xz -> at most `size` + 1 bytes (a larger result is refused by the caller's size check). The decompression stops there: a small
/// download that unpacks to far more than the database never takes that memory.
fn unxz(blob: &[u8], size: u64) -> Option<Vec<u8>> {
    /// A writer that takes `cap` bytes, then refuses (which ends the decompression).
    struct Capped {
        out: Vec<u8>,
        cap: usize,
        full: bool,
    }
    impl std::io::Write for Capped {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            let room = self.cap - self.out.len();
            if b.len() > room {
                self.out.extend_from_slice(&b[..room]);
                self.full = true;
                return Err(std::io::Error::other("larger than the database"));
            }
            self.out.extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut w = Capped {
        out: Vec::new(),
        cap: usize::try_from(size).ok()?.saturating_add(1),
        full: false,
    };
    match lzma_rs::xz_decompress(&mut std::io::BufReader::new(blob), &mut w) {
        Ok(()) => Some(w.out),
        Err(_) if w.full => Some(w.out),
        Err(_) => None,
    }
}

/// Before the copy is replaced: its size and date (100 ns ticks since 1601, as Windows keeps it) go last in fh2mp/gamedb-placed.txt, which
/// keeps the last 4. The shim copies it to mediaoverride with that date, so the copy there is still known as FH2MP's once the server's
/// database changed (shim/src/gamedb_keep.inc). Never blocks playing.
pub fn remember_copy(folder: &Path) {
    let Ok(meta) = std::fs::metadata(local(folder)) else { return };
    let Ok(mtime) = meta.modified() else { return };
    let ns = mtime.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let entry = format!("{} {}", meta.len(), ns / 100 + 116_444_736_000_000_000);
    let path = folder.join(DATA_DIR).join(PLACED);
    let ok = |l: &&str| {
        l.split_once(' ')
            .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty() && (a.to_owned() + b).chars().all(|c| c.is_ascii_digit()))
    };
    let text = std::fs::read(&path).map(|r| String::from_utf8_lossy(&r).into_owned()).unwrap_or_default();
    let mut lines: Vec<String> = text.lines().filter(ok).filter(|l| *l != entry).map(str::to_string).collect();
    lines.push(entry);
    let keep: String = lines[lines.len().saturating_sub(4)..].iter().map(|l| format!("{l}\n")).collect();
    let _ = atomic_write(&path, keep.as_bytes(), 0o644, false);
}

fn open(folder: &Path) -> Result<rusqlite::Connection, GameDbError> {
    rusqlite::Connection::open_with_flags(
        local(folder),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| GameDbError(format!("The server's car database could not be read ({e}).")))
}

fn sql<T>(r: rusqlite::Result<T>) -> Result<T, GameDbError> {
    r.map_err(|e| GameDbError(format!("The server's car database could not be read ({e}).")))
}

/// A number column as f64 (SQLite gives integers or reals).
fn num(v: rusqlite::types::Value) -> Option<f64> {
    match v {
        rusqlite::types::Value::Integer(i) => Some(i as f64),
        rusqlite::types::Value::Real(f) => Some(f),
        _ => None,
    }
}

fn int(v: rusqlite::types::Value) -> Option<i64> {
    if let rusqlite::types::Value::Integer(i) = v { Some(i) } else { None }
}

/// A game that keeps its own car packs reads its own database, in which a car pack's parts look like the game's; the shim needs the
/// server's to tell them apart. Writes fh2mp/base-parts.txt: "p <table> <id>" for every part row, "c <car> <class> <PI in millionths>" for
/// every car. -> the number of lines.
pub fn write_base_parts(folder: &Path) -> Result<usize, GameDbError> {
    let con = open(folder)?;
    let mut lines = vec!["fh2mp-base-parts 1".to_string()];
    let have: Vec<String> = sql(con
        .prepare("SELECT name FROM sqlite_master WHERE type='table'")
        .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect()))?;
    for t in PART_TABLES {
        let table = format!("List_Upgrade{t}");
        if !have.contains(&table) {
            continue;
        }
        let ids: Vec<rusqlite::types::Value> = sql(con
            .prepare(&format!("SELECT Id FROM {table} ORDER BY Id"))
            .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect()))?;
        lines.extend(ids.into_iter().filter_map(int).filter(|i| *i >= 0).map(|i| format!("p {t} {i}")));
    }
    type Row = (rusqlite::types::Value, rusqlite::types::Value, rusqlite::types::Value);
    let cars: Vec<Row> = sql(con
        .prepare("SELECT Id, ClassID, PerformanceIndex FROM Data_Car ORDER BY Id")
        .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect()))?;
    for (car, cls, pi) in cars {
        if let (Some(car), Some(cls), Some(pi)) = (int(car), int(cls), num(pi))
            && car >= 0
            && (0..=255).contains(&cls)
            && (0.0..1000.0).contains(&pi)
        {
            lines.push(format!("c {car} {cls} {}", (pi * 1e6).round() as i64));
        }
    }
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    atomic_write(&folder.join(DATA_DIR).join(BASE_PARTS), text.as_bytes(), 0o644, false).map_err(|e| GameDbError(e.to_string()))?;
    Ok(lines.len())
}

/// The Extra Options package folders: mods/Forza Horizon 2/*, then mods/* without the names Extra Options keeps or one already in
/// mods/Forza Horizon 2.
pub fn pack_dirs(folder: &Path) -> Vec<PathBuf> {
    let reserved: Vec<String> = EXTRA_MODS_RESERVED.iter().map(|s| s.to_lowercase()).collect();
    let mut out = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for (base, skip) in [(folder.join(EXTRA_MODS_DIR), vec![]), (folder.join("mods"), reserved)] {
        let Ok(rd) = std::fs::read_dir(&base) else { continue };
        let mut names: Vec<String> = rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        for n in names {
            let low = n.to_lowercase();
            if skip.contains(&low) || seen.contains(&low) || !base.join(&n).is_dir() {
                continue;
            }
            seen.push(low);
            out.push(base.join(n));
        }
    }
    out
}

fn read_json(p: &Path) -> Option<Value> {
    let raw = std::fs::read(p).ok()?;
    serde_json::from_slice(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw)).ok()
}

/// Whether an Extra Options package changes the game's database (its mod.json names a database): a car pack, or a pack of parts. Play
/// then keeps the player's own database and the packs in it.
pub fn has_database_packs(folder: &Path) -> bool {
    pack_dirs(folder)
        .iter()
        .any(|pack| read_json(&pack.join("mod.json")).is_some_and(|m| m.get("database").and_then(Value::as_str).is_some_and(|s| !s.is_empty())))
}

/// The cars the car packs add (mod.json naming a database.json with Data_Car rows) -> car id -> (bucket, class, PI).
/// A car a pack adds: (its category, class, performance index) as the pack wrote them.
pub type PackCar = (Option<Value>, Option<Value>, Option<Value>);

pub fn pack_cars(folder: &Path) -> BTreeMap<i64, PackCar> {
    let mut out = BTreeMap::new();
    for pack in pack_dirs(folder) {
        let Some(manifest) = read_json(&pack.join("mod.json")) else { continue };
        let Some(rel) = manifest.get("database").and_then(Value::as_str) else {
            continue;
        };
        if Path::new(rel).is_absolute() || rel.replace('\\', "/").split('/').any(|p| p == "..") {
            continue;
        }
        let Some(db) = read_json(&pack.join(rel)) else { continue };
        let t = &db["tables"];
        let buckets: BTreeMap<i64, Value> = t["Data_Car_Buckets"]["insert"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| Some((r.get("CarId")?.as_i64()?, r.get("CarBucket").cloned().unwrap_or(Value::Null))))
            .collect();
        for r in t["Data_Car"]["insert"].as_array().into_iter().flatten() {
            if let Some(car) = r.get("Id").and_then(Value::as_i64).filter(|c| *c > 0) {
                out.insert(
                    car,
                    (buckets.get(&car).cloned(), r.get("ClassID").cloned(), r.get("PerformanceIndex").cloned()),
                );
            }
        }
    }
    out
}

/// For each car a car pack adds that the server's database lacks: up to 5 stock cars, closest first (same category with the nearest PI,
/// then the same class with the nearest PI), for the game server to show the others instead of one fixed stand-in. A car without a
/// candidate is still listed (candidate 0), so players with the same pack see it as it is. -> "<custom>:<a>/<b>...,..." for PUT
/// /v1/me/standins, "" when there is nothing to send.
pub fn custom_standins(folder: &Path) -> Result<String, GameDbError> {
    let packs = pack_cars(folder);
    if packs.is_empty() {
        return Ok(String::new());
    }
    let con = open(folder)?;
    type Row = (rusqlite::types::Value, rusqlite::types::Value, rusqlite::types::Value);
    let rows: Vec<Row> = sql(con
        .prepare("SELECT Id, ClassID, PerformanceIndex FROM Data_Car")
        .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect()))?;
    let stock: BTreeMap<i64, (Option<i64>, f64)> = rows
        .into_iter()
        .filter_map(|(id, cls, pi)| Some((int(id)?, (int(cls), num(pi)?))))
        .collect();
    let pairs: Vec<(rusqlite::types::Value, rusqlite::types::Value)> = sql(con
        .prepare("SELECT CarId, CarBucket FROM Data_Car_Buckets")
        .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()))?;
    let bucket: BTreeMap<i64, Option<i64>> = pairs.into_iter().filter_map(|(c, b)| Some((int(c)?, int(b)))).collect();
    let mut items = Vec::new();
    for (car, (b, cls, pi)) in &packs {
        if stock.contains_key(car) || items.len() >= 64 {
            continue;
        }
        let b = b.as_ref().and_then(Value::as_i64);
        let cls = cls.as_ref().and_then(Value::as_i64);
        let pi = pi.as_ref().and_then(Value::as_f64).unwrap_or(0.0);
        let mut ranked: Vec<(u8, f64, i64)> = stock
            .iter()
            .map(|(s, (scls, spi))| {
                let rank = if b.is_some() && bucket.get(s).copied().flatten() == b {
                    0
                } else if cls.is_some() && *scls == cls {
                    1
                } else {
                    2
                };
                (rank, (spi - pi).abs(), *s)
            })
            .collect();
        ranked.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)).then(x.2.cmp(&y.2)));
        let picks: Vec<String> = ranked
            .iter()
            .filter(|r| r.0 < 2)
            .take(STANDIN_CANDIDATES)
            .map(|r| r.2.to_string())
            .collect();
        items.push(format!("{car}:{}", if picks.is_empty() { "0".to_string() } else { picks.join("/") }));
    }
    Ok(items.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The database as the server sends it unpacks whole; one that unpacks to more stops one byte past the size (refused after), without
    /// unpacking the rest; a damaged download is None.
    #[test]
    fn unxz_stops_one_byte_past_the_size() {
        let xz = |d: &[u8]| {
            let mut out = Vec::new();
            lzma_rs::xz_compress(&mut std::io::BufReader::new(d), &mut out).unwrap();
            out
        };
        let data = vec![7u8; 100_000];
        assert_eq!(unxz(&xz(&data), 100_000), Some(data.clone()));
        let big = vec![0u8; 4 * 1024 * 1024];
        assert_eq!(unxz(&xz(&big), 1000).map(|d| d.len()), Some(1001));
        assert_eq!(unxz(b"not xz at all", 1000), None);
    }

    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("encore-gamedb-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(DATA_DIR)).unwrap();
        d
    }

    #[test]
    fn media_overrides_on_in_every_shape_of_the_file() {
        let d = tmp("ini");
        for (before, after) in [
            ("[Files]\r\nEnableMediaOverrides = 0\r\n", "[Files]\r\nEnableMediaOverrides = 1\r\n"),
            (
                "[General]\r\nx=1\r\n[Files]\r\nOther=2\r\n",
                "[General]\r\nx=1\r\n[Files]\r\nEnableMediaOverrides=1\r\nOther=2\r\n",
            ),
            ("[General]\nx=1\n", "[General]\nx=1\n\n[Files]\nEnableMediaOverrides=1\n"),
        ] {
            std::fs::write(d.join(EXTRA_INI), before).unwrap();
            assert!(ensure_media_overrides(&d).unwrap());
            assert_eq!(std::fs::read_to_string(d.join(EXTRA_INI)).unwrap(), after);
            assert!(!ensure_media_overrides(&d).unwrap());
        }
        std::fs::remove_file(d.join(EXTRA_INI)).unwrap();
        assert!(
            ensure_media_overrides(&d)
                .unwrap_err()
                .0
                .contains("FH2 Extra Options 0.6.1 is not installed")
        );
        std::fs::remove_dir_all(&d).ok();
    }

    fn db(d: &Path) {
        let con = rusqlite::Connection::open(local(d)).unwrap();
        con.execute_batch(
            "CREATE TABLE Data_Car (Id INTEGER, ClassID INTEGER, PerformanceIndex REAL);
             INSERT INTO Data_Car VALUES (100, 3, 512.25), (101, 3, 600.0), (102, 4, 700.5), (103, 5, 950.0);
             CREATE TABLE Data_Car_Buckets (CarId INTEGER, CarBucket INTEGER);
             INSERT INTO Data_Car_Buckets VALUES (100, 7), (101, 8), (102, 7), (103, 9);
             CREATE TABLE List_UpgradeEngine (Id INTEGER); INSERT INTO List_UpgradeEngine VALUES (2), (1), (-1);
             CREATE TABLE List_UpgradeMotorParts (Id INTEGER); INSERT INTO List_UpgradeMotorParts VALUES (5);",
        )
        .unwrap();
    }

    #[test]
    fn base_parts_as_the_shim_reads_them() {
        let d = tmp("parts");
        db(&d);
        assert_eq!(write_base_parts(&d).unwrap(), 8);
        assert_eq!(
            std::fs::read_to_string(d.join(DATA_DIR).join(BASE_PARTS)).unwrap(),
            "fh2mp-base-parts 1\np Engine 1\np Engine 2\np MotorParts 5\nc 100 3 512250000\nc 101 3 600000000\nc 102 4 700500000\nc 103 5 950000000\n"
        );
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn a_package_naming_a_database_is_a_car_pack_and_other_packages_are_not() {
        let d = tmp("packs");
        assert!(!has_database_packs(&d), "no packages");
        let skin = d.join(EXTRA_MODS_DIR).join("Livery");
        std::fs::create_dir_all(&skin).unwrap();
        std::fs::write(skin.join("mod.json"), r#"{"name": "Livery"}"#).unwrap();
        assert!(!has_database_packs(&d), "a package without a database");
        let pack = d.join("mods").join("Cars");
        std::fs::create_dir_all(&pack).unwrap();
        std::fs::write(pack.join("mod.json"), "\u{feff}{\"database\": \"db.json\"}").unwrap();
        assert!(has_database_packs(&d), "an old-layout car pack in mods/");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn standins_same_category_first_then_class() {
        let d = tmp("standins");
        db(&d);
        let pack = d.join(EXTRA_MODS_DIR).join("Pack");
        std::fs::create_dir_all(&pack).unwrap();
        std::fs::write(pack.join("mod.json"), r#"{"database": "db.json"}"#).unwrap();
        std::fs::write(
            pack.join("db.json"),
            r#"{"tables": {"Data_Car": {"insert": [{"Id": 5000, "ClassID": 3, "PerformanceIndex": 590}, {"Id": 101}, {"Id": 5001, "ClassID": 1}]},
                           "Data_Car_Buckets": {"insert": [{"CarId": 5000, "CarBucket": 7}]}}}"#,
        )
        .unwrap();
        // 5000: bucket 7 = 102 (PI 700.5, 110.5 away) and 100 (77.75 away) first, then class 3 = 101; 101 is stock; 5001 has no candidate
        assert_eq!(custom_standins(&d).unwrap(), "5000:100/102/101,5001:0");
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn placed_copies_keep_the_last_four() {
        let d = tmp("placed");
        for i in 0..6u8 {
            std::fs::write(local(&d), vec![0u8; 10 + i as usize]).unwrap();
            remember_copy(&d);
        }
        let t = std::fs::read_to_string(d.join(DATA_DIR).join(PLACED)).unwrap();
        assert_eq!(t.lines().count(), 4);
        assert!(t.lines().last().unwrap().starts_with("15 "));
        std::fs::remove_dir_all(&d).ok();
    }
}
