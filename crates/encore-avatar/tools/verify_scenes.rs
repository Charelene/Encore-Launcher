//! verify-scenes [<dump-dir>]: checks the grid and popup transition tables in src/avedit/ui.rs against the
//! scenes' own dumps.
//!
//! avedit moves each screen on the frames, offsets, depths and opacities its .xur gives it, transcribed by hand
//! into `Scene` and `Popup` tables. This compares every one of those numbers with the scene dump it came from:
//! the eight In/Out frame pairs (LeftIn..BackwardOut) and each `items` timeline key's offset, depth, opacity and
//! curve.
//!
//! The dumps are xurdump's (Encore's tools/xur) text output for AvatarEditor.xex.MEDIA:
//!
//!     xurdump xur GridMain.xur --schema <schema> > GridMain.xml     (likewise Grid, Grid2x3, HeightAndWidth,
//!     Dialog, MessageBox, Tutorial, Progress)
//!
//! from a xurdump that writes each key's curve as the dashboard reads its KEYD record (0x9218dbf0): `/none`,
//! `/ease(in,out,scale)`, `/c<curve>` with `(p1,p2)` for curves 7, 10, 11 and 12, and `.out` / `.inout` for the
//! direction; a linear key has none (Encore's does from 65a5f3f). An older xurdump writes curves 3 to 12 as linear
//! and keeps no ease bytes, which hides them from this check.
//!
//! Exits 1 when anything differs.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const DEFAULT_DUMPS: &str = r"S:\DevCache\avedit-pack\avedit\xur-out";
const RANGES: [&str; 8] = [
    "LeftIn",
    "LeftOut",
    "RightIn",
    "RightOut",
    "ForwardIn",
    "ForwardOut",
    "BackwardIn",
    "BackwardOut",
];

/// A table key: frame, offset across, depth, opacity, curve (`tk` "", `tke` "ease(in,out,scale)").
type Key = (f32, f32, f32, f32, String);
/// A timeline key from a dump: frame, x, y, z, opacity, curve as the dump writes it ("" linear, "none", "ease(0,100,50)",
/// "c10(3,0).out" ...).
type XKey = (f32, f32, f32, f32, f32, String);

fn num(s: &str) -> Option<f32> {
    let s = s.trim();
    if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit() || c == '-' || c == '.') {
        return None;
    }
    s.parse().ok()
}

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// Every `tk(f, x, z, a)` and `tke(f, x, z, a, in, out, scale)` (eased) in a block of ui.rs.
fn rust_keys(block: &str) -> Vec<Key> {
    let b = block.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let eased = block[i..].starts_with("tke(");
        if (eased || block[i..].starts_with("tk(")) && (i == 0 || !is_ident(b[i - 1])) {
            let open = i + if eased { 4 } else { 3 };
            if let Some(close) = block[open..].find(')') {
                let v: Vec<Option<f32>> = block[open..open + close].split(',').map(num).collect();
                let n = if eased { 7 } else { 4 };
                if v.len() == n && v.iter().all(Option::is_some) {
                    let v: Vec<f32> = v.into_iter().flatten().collect();
                    let curve = if eased {
                        format!("ease({},{},{})", v[4], v[5], v[6])
                    } else {
                        String::new()
                    };
                    out.push((v[0], v[1], v[2], v[3], curve));
                }
                i = open + close + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// Every `(a, b)` pair in a block.
fn pairs(block: &str) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    let mut rest = block;
    while let Some(o) = rest.find('(') {
        let Some(c) = rest[o..].find(')') else { break };
        let v: Vec<Option<f32>> = rest[o + 1..o + c].split(',').map(num).collect();
        if v.len() == 2 && v.iter().all(Option::is_some) {
            out.push((v[0].unwrap(), v[1].unwrap()));
        }
        rest = &rest[o + c + 1..];
    }
    out
}

/// The text between `open` (searched from `from`) and the next `close` after it.
fn between<'a>(s: &'a str, from: usize, open: &str, close: &str) -> Option<(&'a str, usize)> {
    let a = from + s[from..].find(open)? + open.len();
    let b = a + s[a..].find(close)?;
    Some((&s[a..b], b + close.len()))
}

fn parse_scene(src: &str, name: &str) -> Option<(Vec<Key>, Vec<(f32, f32)>)> {
    let at = src.find(&format!("static {name}: Scene = Scene {{"))?;
    let (keys, end) = between(src, at, "keys: &[", "],")?;
    let (ranges, _) = between(src, end, "ranges: [", "],")?;
    Some((rust_keys(keys), pairs(ranges)))
}

fn parse_popup(src: &str, name: &str) -> Option<(Vec<Key>, (f32, f32), (f32, f32))> {
    let at = src.find(&format!("static {name}: Popup = Popup {{"))?;
    let (keys, end) = between(src, at, "keys: &[", "],")?;
    let (inf, end) = between(src, end, "in_frames: ", ",\n")?;
    let (outf, _) = between(src, end, "out_frames: ", ",\n")?;
    Some((rust_keys(keys), *pairs(inf).first()?, *pairs(outf).first()?))
}

/// A dump's first `frames:` line (name -> frame) and the keys of its first `timeline <name>:`.
fn parse_xur(path: &Path, timeline: &str) -> Result<(HashMap<String, f32>, Vec<XKey>), String> {
    let txt = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let frames = txt
        .lines()
        .find_map(|l| l.trim_start().strip_prefix("frames: "))
        .ok_or_else(|| format!("{}: no frames line", path.display()))?;
    let mut fr = HashMap::new();
    for tok in frames.split_whitespace() {
        if let Some((n, f)) = tok.split_once('@') {
            if let Ok(f) = f.parse::<u32>() {
                fr.insert(n.to_string(), f as f32);
            }
        }
    }
    let tag = format!("timeline {timeline}: ");
    let at = txt.find(&tag).ok_or_else(|| format!("{}: no timeline {timeline}", path.display()))?;
    let line = txt[at + tag.len()..].lines().next().unwrap_or("");
    let mut keys = Vec::new();
    for part in line.split('|') {
        let part = part.trim_start();
        let digits = part.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            continue;
        }
        let frame: f32 = part[..digits].parse().unwrap_or(0.0);
        let mut rest = &part[digits..];
        let mut interp = "";
        if let Some(r) = rest.strip_prefix('/') {
            let w = r.find(':').unwrap_or(r.len());
            interp = &r[..w];
            rest = &r[w..];
        }
        let Some(props) = rest.strip_prefix(':') else { continue };
        let pos = props.find("Position=(").and_then(|o| {
            let s = &props[o + "Position=(".len()..];
            let v: Vec<Option<f32>> = s[..s.find(')')?].split(',').map(num).collect();
            (v.len() == 3 && v.iter().all(Option::is_some)).then(|| (v[0].unwrap(), v[1].unwrap(), v[2].unwrap()))
        });
        let op = props.find("Opacity=").and_then(|o| {
            let s = &props[o + "Opacity=".len()..];
            let n = s.bytes().take_while(|&c| c.is_ascii_digit() || c == b'-' || c == b'.').count();
            num(&s[..n])
        });
        if let Some((x, y, z)) = pos {
            keys.push((frame, x, y, z, op.unwrap_or(1.0), interp.to_string()));
        }
    }
    Ok((fr, keys))
}

/// A table's linear key stands for a scene's step key (`none`) only where the next key holds the same values.
fn same_curve(mine: &str, xkeys: &[XKey], at: usize) -> bool {
    let x = &xkeys[at];
    if mine == x.5 {
        return true;
    }
    mine.is_empty() && x.5 == "none" && xkeys.get(at + 1).is_none_or(|n| (n.1, n.2, n.3, n.4) == (x.1, x.2, x.3, x.4))
}

fn check_keys(tag: &str, mine: &[Key], xkeys: &[XKey], bad: &mut u32) {
    for k in mine {
        let Some(at) = xkeys.iter().rposition(|x| x.0 == k.0) else {
            println!("  {tag}: key {} is not in the scene's timeline", k.0);
            *bad += 1;
            continue;
        };
        let x = &xkeys[at];
        if (k.1 - x.1).abs() > 0.02 || (k.2 - x.3).abs() > 0.001 || (k.3 - x.4).abs() > 0.001 || !same_curve(&k.4, xkeys, at) {
            println!(
                "  {tag}: key {} ui.rs x={} z={} a={} curve={:?} | scene x={} z={} a={} curve={:?}",
                k.0, k.1, k.2, k.3, k.4, x.1, x.3, x.4, x.5
            );
            *bad += 1;
        }
    }
}

fn frame(fr: &HashMap<String, f32>, name: &str, file: &str) -> Result<f32, String> {
    fr.get(name).copied().ok_or_else(|| format!("{file}: no frame {name}"))
}

fn run(dumps: &Path) -> Result<u32, String> {
    let src_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("avedit").join("ui.rs");
    let src = std::fs::read_to_string(&src_path).map_err(|e| format!("{}: {e}", src_path.display()))?;
    let src = src.replace("\r\n", "\n");
    let mut bad = 0;
    for (name, file, tl) in [
        ("GRID_MAIN_SCENE", "GridMain.xml", "items"),
        ("GRID_SCENE", "Grid.xml", "items"),
        ("GRID_2X3_SCENE", "Grid2x3.xml", "Items"),
        ("HEIGHT_WIDTH_SCENE", "HeightAndWidth.xml", "items"),
    ] {
        let (keys, ranges) = parse_scene(&src, name).ok_or_else(|| format!("ui.rs: no Scene {name}"))?;
        let (fr, xkeys) = parse_xur(&dumps.join(file), tl)?;
        println!("== {name} vs {file} == ({} keys of {}, {} ranges)", keys.len(), xkeys.len(), ranges.len());
        for (i, r) in RANGES.iter().enumerate() {
            let want = (frame(&fr, r, file)?, frame(&fr, &format!("{r}End"), file)?);
            let got = *ranges.get(i).ok_or_else(|| format!("ui.rs: {name} has {} ranges", ranges.len()))?;
            if (got.0 - want.0).abs() > 0.001 || (got.1 - want.1).abs() > 0.001 {
                println!("  range {r}: ui.rs {got:?} vs scene {want:?}");
                bad += 1;
            }
        }
        check_keys(name, &keys, &xkeys, &mut bad);
    }
    for (name, file, tl) in [
        ("POPUP_DIALOG", "Dialog.xml", "items"),
        ("POPUP_MESSAGE", "MessageBox.xml", "items"),
        ("POPUP_TUTORIAL", "Tutorial.xml", "items"),
        ("POPUP_PROGRESS", "Progress.xml", "XuiScene1"),
    ] {
        let (keys, inf, outf) = parse_popup(&src, name).ok_or_else(|| format!("ui.rs: no Popup {name}"))?;
        let (fr, xkeys) = parse_xur(&dumps.join(file), tl)?;
        println!("== {name} vs {file} == ({} keys of {})", keys.len(), xkeys.len());
        for (label, mine, names) in [("in", inf, ("ForwardIn", "ForwardInEnd")), ("out", outf, ("ForwardOut", "ForwardOutEnd"))] {
            let want = (frame(&fr, names.0, file)?, frame(&fr, names.1, file)?);
            if (mine.0 - want.0).abs() > 0.001 || (mine.1 - want.1).abs() > 0.001 {
                println!("  {label} frames: ui.rs {mine:?} vs scene {want:?}");
                bad += 1;
            }
        }
        check_keys(name, &keys, &xkeys, &mut bad);
    }
    Ok(bad)
}

fn main() -> ExitCode {
    let dumps = std::env::args().nth(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(DEFAULT_DUMPS));
    match run(&dumps) {
        Ok(bad) => {
            println!("differences: {bad}");
            if bad == 0 {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(e) => {
            eprintln!("verify-scenes: {e}");
            ExitCode::from(2)
        }
    }
}
