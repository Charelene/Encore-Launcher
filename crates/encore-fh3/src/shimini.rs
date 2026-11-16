//! `fh3mp-shim.ini` beside azimuth.exe: the shim's switches. Encore writes the ones online play needs and keeps every other line as it
//! is (a test rig's own keys, comments), so a player's or developer's additions survive a Play.

use std::path::Path;

use encore_core::paths::atomic_write;

pub const INI_FILE: &str = "fh3mp-shim.ini";

/// The switches of online play, as the shim is tested with them (FH3MP's rigs): the logon patches, cleartext services, the RTA websocket
/// through the shim, the menu's lone search, plain session templates, Car Clubs from the start, and cloud saves.
pub const ONLINE: &[(&str, &str)] = &[
    ("p1", "1"),
    ("encrypt", "false"),
    ("probes", "1"),
    ("p2", "1"),
    ("p3", "1"),
    ("p4", "1"),
    ("xstoken", "1"),
    ("qosfake", "1"),
    ("realsockets", "1"),
    ("nochat", "1"),
    ("grpfix", "1"),
    ("rtareal", "0"),
    ("rtaws", "1"),
    ("solo", "1"),
    ("plain", "1"),
    ("clubsunlock", "1"),
    ("cloud", "1"),
];

fn key_of(line: &str) -> Option<String> {
    let t = line.trim_start_matches('\u{feff}').trim();
    if t.is_empty() || t.starts_with('#') || t.starts_with(';') {
        return None;
    }
    t.split_once('=').map(|(k, _)| k.trim().to_ascii_lowercase())
}

/// `text` with `kv` set: an existing (uncommented) line of a key is replaced, a missing key is added at the end. -> the new text.
pub fn set(text: &str, kv: &[(&str, String)]) -> String {
    let nl = if text.contains("\r\n") || text.is_empty() { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    for (k, v) in kv {
        let line = format!("{k}={v}");
        let mut found = false;
        for l in lines.iter_mut() {
            if key_of(l).as_deref() == Some(*k) {
                *l = line.clone();
                found = true;
            }
        }
        if !found {
            lines.push(line);
        }
    }
    let mut out = lines.join(nl);
    out.push_str(nl);
    out
}

/// The online switches, the server (`lsp=`) and the account's id (`xuid=`, the identity the shim gives the game and the save profile's
/// name) into the folder's ini. -> whether the file changed.
pub fn write_online(folder: &Path, lsp: &str, xuid: u64) -> std::io::Result<bool> {
    let path = folder.join(INI_FILE);
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let mut kv: Vec<(&str, String)> = ONLINE.iter().map(|(k, v)| (*k, v.to_string())).collect();
    kv.push(("lsp", lsp.to_string()));
    kv.push(("xuid", format!("{xuid:#x}")));
    let text = if old.is_empty() {
        set(
            "# FH3MP shim settings. Encore Launcher sets the online switches, lsp= and xuid= before every Play; other lines stay.\r\n",
            &kv,
        )
    } else {
        set(&old, &kv)
    };
    if text == old {
        return Ok(false);
    }
    atomic_write(&path, text.as_bytes(), 0o644, false)?;
    Ok(true)
}

/// A value of the folder's ini (the last uncommented line of the key), lower case as the shim reads it.
pub fn get(folder: &Path, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(folder.join(INI_FILE)).ok()?;
    text.lines()
        .filter(|l| key_of(l).as_deref() == Some(key))
        .filter_map(|l| l.split_once('=').map(|(_, v)| v.trim().to_ascii_lowercase()))
        .next_back()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_keys_are_set_and_the_rest_stays() {
        let rig = "p1=1\r\nlsp=http://127.0.0.1:5080\r\n;directip=1.2.3.4\r\nbindport=5004\r\nxuid=0x9000096d1fb19\r\n";
        let out = set(rig, &[("lsp", "https://fh3-api.forza.scuffed.af".into()), ("cloud", "1".into())]);
        assert_eq!(
            out,
            "p1=1\r\nlsp=https://fh3-api.forza.scuffed.af\r\n;directip=1.2.3.4\r\nbindport=5004\r\nxuid=0x9000096d1fb19\r\ncloud=1\r\n"
        );
        assert_eq!(set(&out, &[("cloud", "1".into())]), out, "nothing changes the second time");
    }

    #[test]
    fn a_new_folder_gets_the_whole_set() {
        let d = std::env::temp_dir().join(format!("encore-fh3-ini-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert!(write_online(&d, "https://fh3-api.forza.scuffed.af", 0x900004a770bbf).unwrap());
        assert!(!write_online(&d, "https://fh3-api.forza.scuffed.af", 0x900004a770bbf).unwrap());
        assert_eq!(get(&d, "xuid").as_deref(), Some("0x900004a770bbf"));
        assert_eq!(get(&d, "lsp").as_deref(), Some("https://fh3-api.forza.scuffed.af"));
        for (k, v) in ONLINE {
            assert_eq!(get(&d, k).as_deref(), Some(*v), "{k}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
