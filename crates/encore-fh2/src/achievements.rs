//! Forza Horizon 2's achievements as the in-game Guide shows them (guide/src/achievements.cpp, by Trinculo54 and the FH2MP Guide): the 88
//! definitions from the Guide's `ach_defs.inc` (the names, descriptions and Gamerscore Xbox Live had; the ids the Achievements mod's), and
//! this player's unlocks from the Achievements mod's own file, `<Azimuth>\fh2-mods\Achievements\User_<id>.ini` (`[unlocked]`,
//! `id=YYYY-MM-DD HH:MM:SS UTC`). Encore only reads that file, as the Guide does; the profile played last is the file written last.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::LazyLock;

/// One achievement: the mod's key, its name and description, its Gamerscore and its group (0 the game, 1 Storm Island, 2 the Porsche
/// Expansion).
#[derive(Clone, Debug, PartialEq)]
pub struct Def {
    pub id: String,
    pub name: String,
    pub desc: String,
    pub g: u32,
    pub group: u8,
}

const DEFS_INC: &str = include_str!("../../../guide/src/ach_defs.inc");

static DEFS: LazyLock<Vec<Def>> = LazyLock::new(|| DEFS_INC.lines().filter_map(def_line).collect());

/// `{"id", "name", "description", 10, 0},` -> the definition (the file's strings carry no escapes).
fn def_line(line: &str) -> Option<Def> {
    let body = line.trim().strip_prefix('{')?.trim_end_matches(',').strip_suffix('}')?;
    let mut parts = body.split('"');
    let mut text = || -> Option<String> {
        parts.next()?;
        parts.next().map(str::to_string)
    };
    let (id, name, desc) = (text()?, text()?, text()?);
    let rest: Vec<&str> = parts.next()?.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    match rest[..] {
        [g, group] => Some(Def {
            id,
            name,
            desc,
            g: g.parse().ok()?,
            group: group.parse().ok()?,
        }),
        _ => None,
    }
}

/// All 88, in the Guide's order: the game's 50, Storm Island's 23, the Porsche Expansion's 15.
pub fn defs() -> &'static [Def] {
    &DEFS
}

/// What this player has unlocked: achievement id -> when (as the mod writes it, UTC).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Unlocks {
    pub when: BTreeMap<String, String>,
}

impl Unlocks {
    pub fn has(&self, id: &str) -> bool {
        self.when.contains_key(id)
    }
    /// Of the 88.
    pub fn count(&self) -> usize {
        defs().iter().filter(|d| self.has(&d.id)).count()
    }
    /// Of the 88.
    pub fn gamerscore(&self) -> u32 {
        defs().iter().filter(|d| self.has(&d.id)).map(|d| d.g).sum()
    }
}

/// The `[unlocked]` section of the mod's file.
pub fn parse(text: &str) -> Unlocks {
    let mut when = BTreeMap::new();
    let mut inside = false;
    for line in text.lines().map(|l| l.trim_end_matches([' ', '\r'])) {
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') {
            inside = line == "[unlocked]";
            continue;
        }
        if inside && let Some((k, v)) = line.split_once('=').filter(|(k, _)| !k.is_empty()) {
            when.insert(k.to_string(), v.to_string());
        }
    }
    Unlocks { when }
}

/// This player's unlocks: the newest `User_*.ini` in the Azimuth folder's `fh2-mods\Achievements` (the mod's `.bak` and `.damaged`
/// copies are not unlock files). None when there is none, or it is being written (no `[unlocked]` yet: the mod repairs it).
pub fn read(azimuth_dir: &Path) -> Option<Unlocks> {
    let dir = azimuth_dir.join("fh2-mods").join("Achievements");
    let newest = std::fs::read_dir(&dir)
        .ok()?
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            n.starts_with("user_") && n.ends_with(".ini")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .max_by_key(|(t, _)| *t)?
        .1;
    let text = std::fs::read(&newest).ok()?;
    let text = String::from_utf8_lossy(&text);
    text.contains("[unlocked]").then(|| parse(&text))
}

/// When an achievement was unlocked, as a local date ("11/16/2026", as the dash writes dates); "" when the mod's time does not read.
pub fn date(when: &str) -> String {
    use chrono::TimeZone;
    let t = when.trim().trim_end_matches("UTC").trim();
    chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M:%S")
        .or_else(|_| chrono::NaiveDate::parse_from_str(t, "%Y-%m-%d").map(|d| d.and_time(chrono::NaiveTime::MIN)))
        .ok()
        .map(|t| chrono::Local.from_utc_datetime(&t).format("%-m/%-d/%Y").to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_88_achievements_and_their_2000_gamerscore() {
        // ach_defs.inc: "All 88 ... (the game's 50, Storm Island's 23, the Porsche Expansion's 15; 2000G)"
        let d = defs();
        assert_eq!(d.len(), 88);
        let per = |g| d.iter().filter(|x| x.group == g).count();
        assert_eq!((per(0), per(1), per(2)), (50, 23, 15));
        assert_eq!(d.iter().map(|x| x.g).sum::<u32>(), 2000);
        assert_eq!(
            d[0],
            Def {
                id: "welcome_festival".into(),
                name: "Welcome to Horizon Europe".into(),
                desc: "Arrive at the Horizon Festival.".into(),
                g: 10,
                group: 0
            }
        );
        assert_eq!(d[87].name, "Widow Maker");
        assert!(
            d.iter().any(|x| x.desc.contains("25,000 Credits")),
            "a comma inside a description stays in it"
        );
    }

    #[test]
    fn the_newest_unlock_file_is_read_and_only_its_unlocked_section() {
        let az = std::env::temp_dir().join(format!("encore-ach-{}", std::process::id()));
        let dir = az.join("fh2-mods").join("Achievements");
        let _ = std::fs::remove_dir_all(&az);
        assert_eq!(read(&az), None, "no mod folder");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("User_1.ini"), "[unlocked]\nwelcome_festival=2026-11-01 10:00:00 UTC\n").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(
            dir.join("User_2.ini"),
            "; the mod's file\n[progress]\ncup_car=3\n[unlocked]\nwelcome_festival=2026-11-16 20:22:03 UTC\ncup_car=2026-11-16 21:00:00 UTC\r\n=bad\n",
        )
        .unwrap();
        std::fs::write(dir.join("User_3.ini.bak"), "[unlocked]\nwidow_maker=2026-11-16 22:00:00 UTC\n").unwrap();
        let u = read(&az).expect("the newest file");
        assert_eq!(u.when.len(), 2, "the newest User_*.ini, its [unlocked] section only: {:?}", u.when);
        assert_eq!((u.count(), u.gamerscore()), (2, 10 + 20));
        assert!(u.has("cup_car") && !u.has("widow_maker"));
        std::fs::write(dir.join("User_2.ini"), "[progress]\n").unwrap();
        assert_eq!(read(&az), None, "a file being written is not read as nothing unlocked");
        let _ = std::fs::remove_dir_all(&az);
    }

    #[test]
    fn an_unlock_time_reads_as_a_date() {
        assert!(date("2026-11-16 12:00:00 UTC").ends_with("/2026"));
        assert_eq!(date("soon"), "");
    }
}
