//! The hotfix document: what the launcher does about a crash between releases, without shipping new code (launcher/fh2mp_launcher/hotfix.py).
//!
//! The server hands out `{"doc": base64 JSON, "sig": base64 Ed25519}` at /v1/hotfix, signed with its own key (`HOTFIX_PUBKEY_B64`). The
//! document is data only:
//!
//! ```text
//! {"schema": 1, "serial": 3, "env": "prod", "expires": "2026-12-01T00:00:00Z", "notice": "...",
//!  "rules": [{"id": "honk-speedometer", "why": "crash at ... (issue #356)",
//!             "match": {"launcher": ">=1.1.5", "shim": "<=1.1.6", "os": ["windows"], "mods": ["<sha256 of a DLL>"]},
//!             "switches": ["NO_HONK"],                              -> the session file's switches= (the shim)
//!             "disableMods": [{"sha256": "...", "reason": "..."}],  -> the mod platform's disabled list, while the rule matches
//!             "refusePlay": "text"}]}                               -> Play is refused with that text
//! ```
//!
//! A rule applies when every part of its match holds (an absent part holds). The newest serial seen is kept: an older document (a replay) is
//! refused, and the last good copy is used when the server cannot be reached. Mods this launcher turned off are turned back on when no rule
//! names them any more; a mod the player turned off stays off. Where a game keeps its mods is the game pack's: `apply_mods` takes the folder.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use crate::version::vkey;

/// The public half of the hotfix key (its own key, so a hotfix can be signed without the release key). `FH2MP_HOTFIX_PUBKEY` replaces it.
pub const HOTFIX_PUBKEY_B64: &str = "Lm0aUDJtUtC/upbOQOduZj5IGs3mWAyM0ix1BJpIZEs=";
pub const CACHE_FILE: &str = "hotfix.json";
/// The mods this launcher put on the platform's disabled list, one file name per line.
pub const OURS_FILE: &str = "hotfix-disabled.txt";
const MAX_RULES: usize = 64;

#[derive(Debug, PartialEq)]
pub struct HotfixError(pub String);

impl std::fmt::Display for HotfixError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn bad<T>(s: impl Into<String>) -> Result<T, HotfixError> {
    Err(HotfixError(s.into()))
}

pub fn hotfix_pubkey() -> String {
    std::env::var("FH2MP_HOTFIX_PUBKEY").unwrap_or_else(|_| HOTFIX_PUBKEY_B64.to_string())
}

fn is_sha(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

fn is_switch(s: &str) -> bool {
    s.len() <= 32
        && s.strip_prefix("NO_")
            .is_some_and(|r| !r.is_empty() && r.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'))
}

/// `<=1.1.5`, `>=1.1.3,<1.1.6`: each part an optional operator and a version.
fn range_parts(spec: &str) -> Option<Vec<(&str, &str)>> {
    spec.split(',')
        .map(|p| {
            let p = p.trim();
            let (op, v) = ["<=", ">=", "==", "<", ">"]
                .iter()
                .find_map(|op| p.strip_prefix(op).map(|v| (*op, v.trim())))
                .unwrap_or(("==", p));
            let (core, _pre) = v.split_once('-').unwrap_or((v, ""));
            let ok = core.split('.').count() == 3 && core.split('.').all(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
            ok.then_some((op, v))
        })
        .collect()
}

/// `1.1.5` in `>=1.1.3,<1.1.6`. An empty version (not installed) is in no range.
pub fn version_in(version: &str, spec: &str) -> bool {
    if version.is_empty() {
        return false;
    }
    let Some(parts) = range_parts(spec) else { return false };
    let k = vkey(version);
    let have = (k.0, k.1, k.2);
    parts.iter().all(|(op, v)| {
        let w = vkey(v);
        let want = (w.0, w.1, w.2);
        match *op {
            "<=" => have <= want,
            ">=" => have >= want,
            "<" => have < want,
            ">" => have > want,
            _ => have == want,
        }
    })
}

/// `expires` as epoch seconds; None for no expiry.
pub fn expires_at(doc: &Value) -> Result<Option<i64>, HotfixError> {
    match doc.get("expires") {
        None | Some(Value::Null) => Ok(None),
        Some(e) => chrono::NaiveDateTime::parse_from_str(e.as_str().unwrap_or(""), "%Y-%m-%dT%H:%M:%SZ")
            .map(|t| Some(t.and_utc().timestamp()))
            .map_err(|_| HotfixError("the hotfix document's expires is not like 2026-12-01T00:00:00Z".into())),
    }
}

fn check_rule(r: &Value) -> Result<(), HotfixError> {
    let id = r
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or(HotfixError("a hotfix rule has no id".into()))?;
    let m = r.get("match").cloned().unwrap_or(json!({}));
    let Some(m) = m.as_object() else {
        return bad(format!("hotfix rule {id}: unknown match"));
    };
    if m.keys().any(|k| !["launcher", "shim", "os", "mods"].contains(&k.as_str())) {
        return bad(format!("hotfix rule {id}: unknown match"));
    }
    for k in ["launcher", "shim"] {
        if let Some(v) = m.get(k)
            && !v.as_str().is_some_and(|s| range_parts(s).is_some())
        {
            return bad(format!("hotfix rule {id}: {k} must be like '<=1.1.5'"));
        }
    }
    if let Some(o) = m.get("os")
        && !o
            .as_array()
            .is_some_and(|a| a.iter().all(|x| matches!(x.as_str(), Some("windows" | "linux"))))
    {
        return bad(format!("hotfix rule {id}: os must list windows and/or linux"));
    }
    if let Some(o) = m.get("mods")
        && !o.as_array().is_some_and(|a| a.iter().all(|x| x.as_str().is_some_and(is_sha)))
    {
        return bad(format!("hotfix rule {id}: mods must be SHA-256 hex digests"));
    }
    if !r
        .get("switches")
        .is_none_or(|s| s.as_array().is_some_and(|a| a.iter().all(|x| x.as_str().is_some_and(is_switch))))
    {
        return bad(format!("hotfix rule {id}: switches must be NO_ names"));
    }
    if !r
        .get("disableMods")
        .is_none_or(|s| s.as_array().is_some_and(|a| a.iter().all(|d| d["sha256"].as_str().is_some_and(is_sha))))
    {
        return bad(format!("hotfix rule {id}: disableMods needs a sha256 for each mod"));
    }
    if let Some(t) = r.get("refusePlay")
        && !t.as_str().is_some_and(|s| !s.is_empty())
    {
        return bad(format!("hotfix rule {id}: refusePlay must be a text"));
    }
    Ok(())
}

/// `{"doc", "sig"}` -> the document, checked: signature, schema, serial, expiry format and every rule's shape.
pub fn verify(signed: &Value, pubkey_b64: &str) -> Result<Value, HotfixError> {
    let (Some(doc), Some(sig)) = (signed.get("doc").and_then(Value::as_str), signed.get("sig").and_then(Value::as_str)) else {
        return bad("the hotfix document is not in the signed form");
    };
    let (Ok(raw), Ok(_)) = (STANDARD.decode(doc), STANDARD.decode(sig)) else {
        return bad("the hotfix document is not in the signed form");
    };
    if !crate::manifest::verify_signature(&raw, sig, pubkey_b64) {
        return bad("the hotfix document's signature is not valid");
    }
    let d: Value = serde_json::from_slice(&raw).map_err(|_| HotfixError("the hotfix document is not JSON".into()))?;
    if d.get("schema") != Some(&json!(1)) || !d.get("serial").and_then(Value::as_i64).is_some_and(|s| s >= 1) {
        return bad("the hotfix document is not in a format this launcher understands");
    }
    expires_at(&d)?;
    let rules = d.get("rules").cloned().unwrap_or(json!([]));
    let Some(rules) = rules.as_array().filter(|r| r.len() <= MAX_RULES) else {
        return bad("the hotfix document's rules are not a list");
    };
    for r in rules {
        check_rule(r)?;
    }
    Ok(d)
}

/// What the rules that apply ask for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    pub serial: i64,
    pub notice: String,
    /// ids of the rules that apply
    pub rules: Vec<String>,
    /// NO_ names, in order, once each
    pub switches: Vec<String>,
    /// sha256 -> reason
    pub disable: BTreeMap<String, String>,
    pub refuse: String,
}

impl Outcome {
    fn of(doc: &Value) -> Outcome {
        Outcome {
            serial: doc["serial"].as_i64().unwrap_or(0),
            notice: doc["notice"].as_str().unwrap_or("").into(),
            ..Default::default()
        }
    }

    fn add(&mut self, r: &Value) {
        let id = r["id"].as_str().unwrap_or("").to_string();
        for s in r["switches"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if !self.switches.iter().any(|x| x == s) {
                self.switches.push(s.into());
            }
        }
        for d in r["disableMods"].as_array().into_iter().flatten() {
            let reason = [d["reason"].as_str(), r["why"].as_str(), Some(id.as_str())]
                .into_iter()
                .flatten()
                .find(|s| !s.is_empty())
                .unwrap_or("");
            self.disable
                .entry(d["sha256"].as_str().unwrap_or("").into())
                .or_insert_with(|| reason.into());
        }
        if let Some(t) = r["refusePlay"].as_str()
            && self.refuse.is_empty()
        {
            self.refuse = t.into();
        }
        self.rules.push(id);
    }

    /// The notice, when a rule applies.
    pub fn notice(&self) -> &str {
        if self.rules.is_empty() { "" } else { &self.notice }
    }
}

pub fn this_os() -> &'static str {
    if cfg!(windows) { "windows" } else { "linux" }
}

/// The rules of `doc` that apply to this setup. `mods` is {sha256: file} of the game's mod DLLs. An expired document, or one made for
/// another environment than the server's (`env`, "prod" / "dev"), asks for nothing.
pub fn evaluate(doc: Option<&Value>, launcher: &str, shim: &str, mods: &HashMap<String, String>, os: &str, now: i64, env: Option<&str>) -> Outcome {
    let Some(doc) = doc else { return Outcome::default() };
    if let (Some(de), Some(e)) = (doc.get("env").and_then(Value::as_str), env)
        && !de.is_empty()
        && de != e
    {
        tracing::warn!(target: "hotfix", doc_env = de, server_env = e, serial = doc["serial"].as_i64(), "hotfix.other_env");
        return Outcome::default();
    }
    if expires_at(doc).ok().flatten().is_some_and(|x| now >= x) {
        return Outcome::default();
    }
    let mut res = Outcome::of(doc);
    for r in doc["rules"].as_array().into_iter().flatten() {
        let m = &r["match"];
        if let Some(s) = m["launcher"].as_str()
            && !version_in(launcher, s)
        {
            continue;
        }
        if let Some(s) = m["shim"].as_str()
            && !version_in(shim, s)
        {
            continue;
        }
        if let Some(o) = m["os"].as_array()
            && !o.iter().any(|x| x == os)
        {
            continue;
        }
        if let Some(ms) = m["mods"].as_array()
            && !ms.iter().filter_map(Value::as_str).any(|s| mods.contains_key(s))
        {
            continue;
        }
        res.add(r);
    }
    res
}

/// The last good document, kept in the cache folder, and the serial rule. The file holds {"signed": ...} for a document in force, or
/// {"floor": n} once the server stopped serving document n: then no document applies, and n or older is never taken again.
pub struct Store {
    pub path: PathBuf,
    pub pubkey: String,
}

impl Store {
    pub fn new(cache_dir: &Path) -> Store {
        Store {
            path: cache_dir.join(CACHE_FILE),
            pubkey: hotfix_pubkey(),
        }
    }

    /// -> (document in force, the lowest serial still taken).
    pub fn load(&self) -> (Option<Value>, i64) {
        let kept: Value = match std::fs::read(&self.path) {
            Ok(raw) => match serde_json::from_slice(&raw) {
                Ok(v) => v,
                Err(_) => {
                    tracing::warn!(target: "hotfix", error = "not JSON", "hotfix.cache_unreadable");
                    return (None, 0);
                }
            },
            Err(_) => return (None, 0),
        };
        if let Some(f) = kept.get("floor").and_then(Value::as_i64) {
            return (None, f + 1);
        }
        match verify(&kept["signed"], &self.pubkey) {
            Ok(d) => {
                let s = d["serial"].as_i64().unwrap_or(0);
                (Some(d), s)
            }
            Err(e) => {
                tracing::warn!(target: "hotfix", error = %e, "hotfix.cache_unreadable");
                (None, 0)
            }
        }
    }

    fn keep(&self, v: &Value) {
        if let Some(d) = self.path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Err(e) = crate::paths::atomic_write(&self.path, v.to_string().as_bytes(), 0o644, false) {
            tracing::warn!(target: "hotfix", error = %e, "hotfix.cache_not_written");
        }
    }

    /// What the server sent -> the document to use. None for `signed` means the server could not be asked: the kept one stays.
    pub fn update(&self, signed: Option<&Value>) -> Option<Value> {
        let (old, floor) = self.load();
        let Some(signed) = signed else { return old };
        if signed.get("doc").and_then(Value::as_str).is_none_or(str::is_empty) {
            if let Some(o) = &old {
                self.keep(&json!({"floor": o["serial"]}));
                tracing::info!(target: "hotfix", serial = o["serial"].as_i64(), "hotfix.withdrawn");
            }
            return None;
        }
        let doc = match verify(signed, &self.pubkey) {
            Ok(d) => d,
            Err(e) => {
                tracing::warn!(target: "hotfix", error = %e, kept_serial = old.as_ref().and_then(|o| o["serial"].as_i64()), "hotfix.refused");
                return old;
            }
        };
        let serial = doc["serial"].as_i64().unwrap_or(0);
        if serial < floor {
            tracing::warn!(target: "hotfix", served = serial, lowest_taken = floor, "hotfix.older_refused");
            return old;
        }
        if old.as_ref().is_none_or(|o| o["serial"].as_i64() != Some(serial)) {
            self.keep(&json!({"signed": signed}));
            tracing::info!(target: "hotfix", serial, rules = doc["rules"].as_array().map_or(0, Vec::len), "hotfix.stored");
        }
        Some(doc)
    }
}

fn read_lines(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .map(|t| {
            t.trim_start_matches('\u{feff}')
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Puts the mods `res` disables on the mod platform's disabled list (`mods_dir/<list>`) and takes off the ones this launcher put there that
/// no rule names now. `mods` maps sha256 to the file's path relative to the game folder; only files directly in `mods_dir` (relative
/// `mods_rel`) can be listed. -> the file names turned off now.
pub fn apply_mods(mods_dir: &Path, mods_rel: &str, list: &str, res: &Outcome, mods: &HashMap<String, String>) -> std::io::Result<Vec<String>> {
    let listed = read_lines(&mods_dir.join(list));
    let ours = read_lines(&mods_dir.join(OURS_FILE));
    let prefix = format!("{mods_rel}/");
    // the folder's part compared without case on the same bytes it is cut at (lowercasing can change a string's length, so the lowered
    // name's prefix length is not always the name's)
    let mut want: Vec<String> = res
        .disable
        .keys()
        .filter_map(|sha| mods.get(sha))
        .filter_map(|rel| {
            let head = rel.get(..prefix.len())?;
            head.eq_ignore_ascii_case(&prefix).then(|| rel[prefix.len()..].to_string())
        })
        .collect();
    want.sort();
    want.dedup();
    let low = |v: &[String]| v.iter().map(|s| s.to_lowercase()).collect::<Vec<_>>();
    let (listed_low, want_low) = (low(&listed), low(&want));
    let added: Vec<String> = want.iter().filter(|n| !listed_low.contains(&n.to_lowercase())).cloned().collect();
    let released: Vec<String> = ours.iter().filter(|n| !want_low.contains(&n.to_lowercase())).cloned().collect();
    if added.is_empty() && released.is_empty() {
        return Ok(vec![]);
    }
    let rel_low = low(&released);
    let mut new_list: Vec<String> = listed.into_iter().filter(|n| !rel_low.contains(&n.to_lowercase())).collect();
    new_list.extend(added.iter().cloned());
    let mut new_ours: Vec<String> = ours.into_iter().filter(|n| !released.contains(n)).collect();
    new_ours.extend(added.iter().cloned());
    std::fs::create_dir_all(mods_dir)?;
    // one name a line; an empty list is an empty file, not one blank line
    let lines = |v: &[String]| if v.is_empty() { String::new() } else { format!("{}\n", v.join("\n")) };
    crate::paths::atomic_write(&mods_dir.join(list), lines(&new_list).as_bytes(), 0o644, false)?;
    crate::paths::atomic_write(&mods_dir.join(OURS_FILE), lines(&new_ours).as_bytes(), 0o644, false)?;
    for n in &added {
        tracing::warn!(target: "hotfix", m = %n, serial = res.serial, rules = %res.rules.join(","), "hotfix.mod_disabled");
    }
    for n in &released {
        tracing::info!(target: "hotfix", m = %n, serial = res.serial, "hotfix.mod_enabled");
    }
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn sign(doc: &Value, key: &SigningKey) -> Value {
        let raw = doc.to_string();
        json!({"doc": STANDARD.encode(&raw), "sig": STANDARD.encode(key.sign(raw.as_bytes()).to_bytes())})
    }

    fn key() -> (SigningKey, String) {
        let k = SigningKey::from_bytes(&[9u8; 32]);
        let pk = STANDARD.encode(k.verifying_key().to_bytes());
        (k, pk)
    }

    const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn doc(serial: i64) -> Value {
        json!({"schema": 1, "serial": serial, "env": "prod", "notice": "A known crash is being worked on.",
            "rules": [
                {"id": "honk", "why": "crash #356", "match": {"shim": "<=1.1.6", "mods": [SHA]}, "switches": ["NO_HONK"],
                 "disableMods": [{"sha256": SHA}]},
                {"id": "old", "match": {"launcher": "<1.4.0"}, "refusePlay": "Update the launcher."},
                {"id": "linux", "match": {"os": ["linux"]}, "switches": ["NO_X"]}]})
    }

    #[test]
    fn rules_apply_by_version_os_and_mods() {
        let mods = HashMap::from([(SHA.to_string(), "fh2-mods/HonkHonk.dll".to_string())]);
        let d = doc(3);
        let r = evaluate(Some(&d), "2.0.0", "1.1.5", &mods, "windows", 0, Some("prod"));
        assert_eq!(
            (r.rules.clone(), r.switches.clone(), r.refuse.as_str()),
            (vec!["honk".to_string()], vec!["NO_HONK".to_string()], "")
        );
        assert_eq!(r.disable.get(SHA).map(String::as_str), Some("crash #356"));
        assert_eq!(r.notice(), "A known crash is being worked on.");
        let r = evaluate(Some(&d), "1.3.9", "1.2.0", &HashMap::new(), "linux", 0, Some("prod"));
        assert_eq!(
            (r.rules, r.refuse.as_str()),
            (vec!["old".to_string(), "linux".to_string()], "Update the launcher.")
        );
        assert!(evaluate(Some(&d), "1.3.9", "", &mods, "windows", 0, Some("dev")).rules.is_empty());
        let mut exp = d.clone();
        exp["expires"] = json!("2026-01-01T00:00:00Z");
        assert!(
            evaluate(Some(&exp), "1.3.9", "", &mods, "windows", 1_800_000_000, Some("prod"))
                .rules
                .is_empty()
        );
        assert!(version_in("1.1.5", ">=1.1.3,<1.1.6") && !version_in("1.1.6", ">=1.1.3,<1.1.6") && !version_in("", "<=9.0.0"));
    }

    #[test]
    fn signature_and_shape_are_checked() {
        let (k, pk) = key();
        assert!(verify(&sign(&doc(1), &k), &pk).is_ok());
        assert!(verify(&sign(&doc(1), &k), HOTFIX_PUBKEY_B64).unwrap_err().0.contains("signature"));
        let mut bad = doc(1);
        bad["rules"][0]["switches"] = json!(["HONK"]);
        assert!(verify(&sign(&bad, &k), &pk).unwrap_err().0.contains("NO_ names"));
        let mut bad = doc(1);
        bad["rules"][0]["match"]["gpu"] = json!("x");
        assert!(verify(&sign(&bad, &k), &pk).unwrap_err().0.contains("unknown match"));
        assert!(verify(&json!({"doc": "x"}), &pk).is_err());
    }

    #[test]
    fn the_store_keeps_the_newest_and_refuses_replays() {
        let (k, pk) = key();
        let dir = std::env::temp_dir().join(format!("encore-hotfix-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = Store {
            path: dir.join(CACHE_FILE),
            pubkey: pk,
        };
        assert_eq!(s.update(Some(&sign(&doc(2), &k))).unwrap()["serial"], 2);
        assert_eq!(s.update(None).unwrap()["serial"], 2, "offline: the kept copy");
        assert_eq!(s.update(Some(&sign(&doc(1), &k))).unwrap()["serial"], 2, "an older serial is a replay");
        assert!(s.update(Some(&json!({}))).is_none(), "withdrawn");
        assert!(s.update(Some(&sign(&doc(2), &k))).is_none(), "the withdrawn serial is not taken again");
        assert_eq!(s.update(Some(&sign(&doc(3), &k))).unwrap()["serial"], 3);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn mods_go_on_the_disabled_list_and_come_off_again_while_the_players_own_stay() {
        let dir = std::env::temp_dir().join(format!("encore-hotfix-mods-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("platform-disabled.txt"), "Mine.dll\n").unwrap();
        let mods = HashMap::from([(SHA.to_string(), "fh2-mods/HonkHonk.dll".to_string())]);
        let (k, pk) = key();
        let d = verify(&sign(&doc(1), &k), &pk).unwrap();
        let r = evaluate(Some(&d), "2.0.0", "1.1.5", &mods, "windows", 0, None);
        assert_eq!(
            apply_mods(&dir, "fh2-mods", "platform-disabled.txt", &r, &mods).unwrap(),
            vec!["HonkHonk.dll"]
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("platform-disabled.txt")).unwrap(),
            "Mine.dll\nHonkHonk.dll\n"
        );
        assert!(apply_mods(&dir, "fh2-mods", "platform-disabled.txt", &r, &mods).unwrap().is_empty());
        apply_mods(&dir, "fh2-mods", "platform-disabled.txt", &Outcome::default(), &mods).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("platform-disabled.txt")).unwrap(), "Mine.dll\n");

        // a list that ends empty is an empty file, not a blank line; the folder's part of a mod's path is matched without case
        std::fs::write(dir.join("platform-disabled.txt"), "").unwrap();
        let mods = HashMap::from([(SHA.to_string(), "FH2-MODS/HonkHonk.dll".to_string())]);
        let r = evaluate(Some(&d), "2.0.0", "1.1.5", &mods, "windows", 0, None);
        assert_eq!(
            apply_mods(&dir, "fh2-mods", "platform-disabled.txt", &r, &mods).unwrap(),
            vec!["HonkHonk.dll"]
        );
        apply_mods(&dir, "fh2-mods", "platform-disabled.txt", &Outcome::default(), &mods).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("platform-disabled.txt")).unwrap(), "");
        std::fs::remove_dir_all(&dir).ok();
    }
}
