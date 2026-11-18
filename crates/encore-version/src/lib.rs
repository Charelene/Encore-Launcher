//! Version strings as every Encore product compares them, after the FH2MP launcher (launcher/fh2mp_launcher/updater.py vkey, newer,
//! at_least, line): `1.2.3`, `v1.2.3`, `1.2.3-rc4`, `1.2.3-debug`. A pre-release sorts before its release, rc10 after rc9. No
//! dependencies: Encore's stub (encore-stub) picks the newest installed version with it.

/// (major, minor, patch, 0 for a pre-release / 1 for a release, rc number, suffix). Not a version: all zero.
pub fn vkey(v: &str) -> (u64, u64, u64, u8, u64, String) {
    let v = v.trim();
    let s = v.strip_prefix('v').unwrap_or(v);
    let (core, suffix, plus) = match s.find(['-', '+']) {
        Some(i) => (&s[..i], &s[i + 1..], s[i..].starts_with('+')),
        None => (s, "", false),
    };
    let nums: Vec<&str> = core.split('.').collect();
    let parsed: Option<Vec<u64>> = (nums.len() == 3).then(|| nums.iter().map(|n| n.parse().ok()).collect()).flatten();
    let Some(n) = parsed else { return (0, 0, 0, 0, 0, String::new()) };
    let pre = if suffix.is_empty() || plus { 1 } else { 0 };
    let rc = suffix
        .strip_prefix("rc")
        .and_then(|r| r.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok())
        .unwrap_or(0);
    (n[0], n[1], n[2], pre, rc, suffix.to_string())
}

/// `a` is a later version than `b`.
pub fn newer(a: &str, b: &str) -> bool {
    vkey(a) > vkey(b)
}

/// `have` is the same as or later than `need`; nothing is required of an empty or 0.0.0 `need`. Our own debug builds always pass.
pub fn at_least(have: &str, need: &str) -> bool {
    let n = vkey(need);
    if need.trim().is_empty() || (n.0, n.1, n.2) == (0, 0, 0) {
        return true;
    }
    have.ends_with("-debug") || vkey(have) >= n
}

/// The X.Y release line (`1.1` for 1.1.5, v1.1.5, 1.1.5-rc2), "" when it is not a version.
pub fn line(v: &str) -> String {
    let k = vkey(v);
    if (k.0, k.1, k.2) == (0, 0, 0) && !v.trim_start_matches('v').starts_with("0.0.0") {
        String::new()
    } else {
        format!("{}.{}", k.0, k.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordering_as_updater_py() {
        assert!(newer("1.2.0", "1.1.9"));
        assert!(newer("1.2.0", "1.2.0-rc9"));
        assert!(newer("1.2.0-rc10", "1.2.0-rc9"));
        assert!(newer("v1.4.1", "1.4.0"));
        assert!(!newer("1.4.1", "v1.4.1"));
        assert!(!newer("garbage", "0.0.1"));
        assert!(newer("1.0.0+build", "1.0.0-rc1"));
    }

    #[test]
    fn minimums() {
        assert!(at_least("1.4.1", "1.4.1") && at_least("2.0.0", "1.4.1"));
        assert!(!at_least("1.4.0", "1.4.1") && !at_least("1.4.1-rc2", "1.4.1"));
        assert!(at_least("0.1.0-debug", "9.9.9"));
        assert!(at_least("", "") && at_least("", "0.0.0"));
        assert!(!at_least("", "1.0.0"));
    }

    #[test]
    fn lines() {
        assert_eq!(line("1.1.5"), "1.1");
        assert_eq!(line("v1.1.5-rc2"), "1.1");
        assert_eq!(line("nope"), "");
    }
}
