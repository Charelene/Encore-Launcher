//! Version strings as every Encore product reads and compares them: `[v]MAJOR.MINOR.PATCH[-rcN][-debug]`. The rules are written once,
//! as test vectors, in `testdata/vectors.tsv` (a copy of the one the Go package `version` runs too); this crate and that package both run it, so the
//! launcher, its stub and the servers cannot disagree. No dependencies: Encore's stub picks the newest installed version with it.
//!
//! Moved from Encore-Launcher's `crates/encore-version` (2026-11-20). One change from that copy, to match the server: `1.0.0+build` and
//! `garbage-debug` are not versions any more (the LSP has only ever accepted X.Y.Z, -rcN and -debug).

/// The parts of a version: (major, minor, patch, 1 for a release / 0 for a pre-release, rc number, what follows the numbers).
/// Not a version: all zero and an empty suffix, which sorts below every version.
pub fn vkey(v: &str) -> (u64, u64, u64, u8, u64, String) {
    parse(v)
        .map(|p| (p.major, p.minor, p.patch, u8::from(!p.pre()), p.rc, p.suffix))
        .unwrap_or((0, 0, 0, 0, 0, String::new()))
}

struct Parsed {
    major: u64,
    minor: u64,
    patch: u64,
    rc: u64,
    has_rc: bool,
    debug: bool,
    suffix: String,
}

impl Parsed {
    fn pre(&self) -> bool {
        self.has_rc || self.debug
    }
}

fn number(s: &str) -> Option<u64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

fn parse(v: &str) -> Option<Parsed> {
    let s = v.trim();
    let s = s.strip_prefix('v').unwrap_or(s);
    let (core, suffix) = match s.find('-') {
        Some(i) if i + 1 < s.len() => (&s[..i], &s[i + 1..]),
        Some(_) => return None, // "1.2.3-"
        None => (s, ""),
    };
    let mut nums = core.split('.');
    let (major, minor, patch) = (number(nums.next()?)?, number(nums.next()?)?, number(nums.next()?)?);
    if nums.next().is_some() {
        return None;
    }
    let (rest, debug) = match suffix.strip_suffix("debug") {
        Some(r) if r.is_empty() || (r.len() > 1 && r.ends_with('-')) => (&r[..r.len().saturating_sub(1)], true),
        _ => (suffix, false),
    };
    let (rc, has_rc) = match rest {
        "" => (0, false),
        r => (number(r.strip_prefix("rc")?)?, true),
    };
    Some(Parsed {
        major,
        minor,
        patch,
        rc,
        has_rc,
        debug,
        suffix: suffix.to_string(),
    })
}

/// `v` is a version.
pub fn valid(v: &str) -> bool {
    parse(v).is_some()
}

/// `a` is a later version than `b`; something that is not a version sorts below every version.
pub fn newer(a: &str, b: &str) -> bool {
    match (parse(a), parse(b)) {
        (None, _) => false,
        (Some(_), None) => true,
        (Some(_), Some(_)) => key(a) > key(b),
    }
}

fn key(v: &str) -> (u64, u64, u64, u8, u64) {
    let k = vkey(v);
    (k.0, k.1, k.2, k.3, k.4)
}

/// `have` meets the minimum `need`. Nothing is required when `need` is empty, not a version, or 0.0.0; our own -debug builds meet
/// every minimum.
pub fn at_least(have: &str, need: &str) -> bool {
    let Some(n) = parse(need) else { return true };
    if (n.major, n.minor, n.patch) == (0, 0, 0) {
        return true;
    }
    match parse(have) {
        None => false,
        Some(h) => h.debug || key(have) >= key(need),
    }
}

/// The MAJOR.MINOR release line (`1.1` for 1.1.5, v1.1.5, 1.1.5-rc2), "" when it is not a version.
pub fn line(v: &str) -> String {
    parse(v).map(|p| format!("{}.{}", p.major, p.minor)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const VECTORS: &str = include_str!("../testdata/vectors.tsv");

    /// Every line of the shared vectors file, the rules the Go package follows too.
    #[test]
    fn vectors() {
        let mut ran = std::collections::BTreeMap::new();
        let mut failures = Vec::new();
        for (i, text) in VECTORS.lines().enumerate() {
            if text.is_empty() || text.starts_with('#') {
                continue;
            }
            let mut col: Vec<&str> = text.split('\t').collect();
            assert!(
                (2..=4).contains(&col.len()),
                "vectors.tsv:{}: want 2 to 4 tab-separated fields, got {}",
                i + 1,
                col.len()
            );
            col.resize(4, "");
            let (kind, a, b, want) = (col[0], col[1], col[2], col[3]);
            let got = match kind {
                "valid" => valid(a).to_string(),
                "newer" => newer(a, b).to_string(),
                "at_least" => at_least(a, b).to_string(),
                "line" => line(a),
                other => panic!("vectors.tsv:{}: unknown kind {other:?}", i + 1),
            };
            *ran.entry(kind).or_insert(0) += 1;
            if got != want {
                failures.push(format!("vectors.tsv:{}: {kind}({a:?}, {b:?}) = {got:?}, want {want:?}", i + 1));
            }
        }
        assert!(failures.is_empty(), "\n{}", failures.join("\n"));
        for kind in ["valid", "newer", "at_least", "line"] {
            assert!(ran.contains_key(kind), "vectors.tsv has no {kind} cases");
        }
    }

    /// The stub sorts installed versions by vkey and skips names whose key is the empty one.
    #[test]
    fn stub_order() {
        let mut v = vec!["2.1.0", "2.1.1", "2.1.1-rc2", "2.0.9"];
        v.sort_by_key(|s| std::cmp::Reverse(vkey(s)));
        assert_eq!(v, ["2.1.1", "2.1.1-rc2", "2.1.0", "2.0.9"]);
        assert_eq!(vkey("2.1.1.partial"), vkey(""));
    }
}
