//! audit [<media-dir>] [<xurdump>] [<schema>]: what the console's scenes draw and play, against what avedit
//! draws and plays.
//!
//! Every .xur in the editor's MEDIA is dumped once with Encore's xurdump (into xur-all/) and mined for the
//! pictures it draws and the sounds it plays. avedit's source is scanned for the names it uses - literally, or
//! through a format! pattern such as "{icon}_selected.png" - and the difference is the audit: art and sounds
//! the console puts on a screen that avedit draws without them.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

const DEFAULT_MEDIA: &str = r"S:\DevCache\avedit-pack\avedit\dump\AvatarEditor\AvatarEditor.xex.MEDIA";
const DEFAULT_XURDUMP: &str = r"S:\DevCache\target\encore\debug\xurdump.exe";
const DEFAULT_SCHEMA: &str = r"S:\Forza\Projects\Encore-Launcher\tools\xur\schema";
const OUT: &str = r"S:\DevCache\avedit-pack\avedit\xur-all";

fn name_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'/' | b' ' | b'-')
}

fn picture_ext(s: &str, any_case: bool) -> bool {
    let tail = if s.len() >= 4 { &s[s.len() - 4..] } else { return false };
    if any_case {
        tail.eq_ignore_ascii_case(".png") || tail.eq_ignore_ascii_case(".jpg")
    } else {
        tail == ".png" || tail == ".jpg"
    }
}

/// String literals made only of file-name characters and ending in .png or .jpg (any case).
fn literals(src: &str) -> BTreeSet<String> {
    let b = src.as_bytes();
    let mut out = BTreeSet::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'"' {
            let j = i + 1 + b[i + 1..].iter().take_while(|&&c| name_char(c)).count();
            let body = &src[i + 1..j];
            if j < b.len() && b[j] == b'"' && body.len() > 4 && picture_ext(body, true) {
                out.insert(body.to_string());
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// format! patterns with one placeholder, ending in .png or .jpg: (text before it, text after it, lower case).
/// A pattern whose fixed text is under four characters says too little and is left out.
fn patterns(src: &str) -> Vec<(String, String)> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'"' {
            let a = i + 1 + b[i + 1..].iter().take_while(|&&c| name_char(c)).count();
            if a < b.len() && b[a] == b'{' {
                if let Some(close) = src[a + 1..].find(|c| c == '{' || c == '}').map(|k| a + 1 + k) {
                    if b[close] == b'}' {
                        let e = close + 1 + b[close + 1..].iter().take_while(|&&c| name_char(c)).count();
                        let tail = &src[close + 1..e];
                        if e < b.len() && b[e] == b'"' && tail.len() >= 4 && picture_ext(tail, false) {
                            let pre = &src[i + 1..a];
                            let post = &tail[..tail.len() - 4];
                            if pre.len() + post.len() >= 4 {
                                out.push((pre.to_ascii_lowercase(), post.to_ascii_lowercase()));
                            }
                            i = e + 1;
                            continue;
                        }
                    }
                }
            }
        }
        i += 1;
    }
    out
}

/// The texts of `<open>...<close>` with no `"` inside, for every occurrence.
fn quoted<'a>(s: &'a str, open: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(o) = rest.find(open) {
        let body = &rest[o + open.len()..];
        match body.find('"') {
            Some(c) => {
                out.push(&body[..c]);
                rest = &body[c + 1..];
            }
            None => break,
        }
    }
    out
}

/// Sound names avedit plays: sfx("x"), play_named("x"), music_want = Some(("x", Slot::File("x"), a table line
/// holding just "x", (four spaces in), and the fixed part of audio.sfx(&format!("x_...")).
fn sounds(src: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for open in ["sfx(\"", "play_named(\"", "Slot::File(\""] {
        let mut rest = src;
        while let Some(o) = rest.find(open) {
            let body = &rest[o + open.len()..];
            if let Some(c) = body.find('"') {
                if c > 0 && body[c + 1..].starts_with(')') {
                    out.insert(body[..c].to_lowercase());
                }
            }
            rest = body;
        }
    }
    let mut rest = src;
    while let Some(o) = rest.find("music_want") {
        let body = rest[o + "music_want".len()..].trim_start();
        if let Some(b) = body.strip_prefix('=') {
            if let Some(b) = b.trim_start().strip_prefix("Some((\"") {
                if let Some(c) = b.find('"') {
                    if c > 0 {
                        out.insert(b[..c].to_lowercase());
                    }
                }
            }
        }
        rest = &rest[o + "music_want".len()..];
    }
    for line in src.lines() {
        let lead = line.bytes().take_while(|c| c.is_ascii_whitespace()).count();
        if lead != 4 {
            continue;
        }
        let t = line[4..].trim_end();
        if let Some(name) = t.strip_prefix('"').and_then(|t| t.strip_suffix("\",")) {
            if !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
                out.insert(name.to_lowercase());
            }
        }
    }
    let open = "audio.sfx(&format!(\"";
    let mut rest = src;
    while let Some(o) = rest.find(open) {
        let body = &rest[o + open.len()..];
        let run = body.bytes().take_while(|&c| c.is_ascii_lowercase() || c == b'_').count();
        // The longest prefix of the run that an underscore follows.
        if let Some(k) = body.as_bytes()[..run].iter().rposition(|&c| c == b'_').filter(|&k| k > 0) {
            out.insert(body[..k].to_string());
        }
        rest = body;
    }
    out
}

fn stem(s: &str) -> &str {
    let name_start = s.rfind(['/', '\\']).map(|k| k + 1).unwrap_or(0);
    match s[name_start..].rfind('.') {
        Some(d) if d > 0 => &s[..name_start + d],
        _ => s,
    }
}

fn run(media: &Path, xurdump: &Path, schema: &Path) -> Result<(), String> {
    let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut src = String::new();
    let mut stack = vec![src_dir];
    let mut files = Vec::new();
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).map_err(|e| format!("{}: {e}", d.display()))? {
            let p = e.map_err(|e| e.to_string())?.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                files.push(p);
            }
        }
    }
    for f in files {
        src.push_str(
            &std::fs::read_to_string(&f)
                .map_err(|e| format!("{}: {e}", f.display()))?
                .replace("\r\n", "\n"),
        );
    }
    let pics = literals(&src);
    let pats = patterns(&src);
    let sfx = sounds(&src);
    let named = |p: &str| {
        let n = p.rsplit('/').next().unwrap_or(p);
        let l = n.to_ascii_lowercase();
        pics.contains(n)
            || pats.iter().any(|(pre, post)| {
                l.len() >= pre.len() + post.len() + 4 && picture_ext(&l, true) && l.starts_with(pre.as_str()) && {
                    let body = &l[..l.len() - 4];
                    body.ends_with(post.as_str()) && !body[pre.len()..body.len() - post.len()].contains('/')
                }
            })
    };

    let out = Path::new(OUT);
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut scenes: Vec<String> = std::fs::read_dir(media)
        .map_err(|e| format!("{}: {e}", media.display()))?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|f| f.to_ascii_lowercase().ends_with(".xur"))
        .collect();
    scenes.sort();
    let mut rows = Vec::new();
    for f in &scenes {
        let xml = out.join(format!("{}.xml", stem(f)));
        if !xml.exists() {
            let dump = Command::new(xurdump)
                .arg("xur")
                .arg(media.join(f))
                .arg("--schema")
                .arg(schema)
                .stderr(Stdio::null())
                .output()
                .map_err(|e| format!("{}: {e}", xurdump.display()))?;
            std::fs::write(&xml, &dump.stdout).map_err(|e| format!("{}: {e}", xml.display()))?;
        }
        let bytes = std::fs::read(&xml).map_err(|e| format!("{}: {e}", xml.display()))?;
        let t = String::from_utf8_lossy(&bytes);
        let mut drawn: BTreeSet<&str> = BTreeSet::new();
        for open in ["ImagePath=\"", "TextureFileName=\""] {
            drawn.extend(quoted(&t, open).into_iter().filter(|s| !s.is_empty()));
        }
        let played: BTreeSet<&str> = quoted(&t, "File=\"").into_iter().filter(|s| s.len() > 4 && s.ends_with(".xma")).collect();
        let mp: Vec<String> = drawn
            .iter()
            .filter(|p| picture_ext(p, true) && !named(p))
            .map(|s| s.to_string())
            .collect();
        let ms: Vec<String> = played
            .iter()
            .filter(|s| !sfx.contains(&stem(s).to_lowercase()))
            .map(|s| s.to_string())
            .collect();
        rows.push((f.clone(), mp, ms));
    }

    println!("== pictures a scene draws that avedit never draws ==");
    for (f, mp, _) in &rows {
        if !mp.is_empty() {
            println!("\n{f}");
            for p in mp {
                println!("    {p}");
            }
        }
    }
    println!("\n== sounds a scene plays that avedit never plays ==");
    for (f, _, ms) in &rows {
        if !ms.is_empty() {
            println!("\n{f}");
            for s in ms {
                println!("    {s}");
            }
        }
    }
    println!("\n{} scenes checked", rows.len());
    Ok(())
}

fn main() -> ExitCode {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize, d: &str| PathBuf::from(a.get(i).map(String::as_str).unwrap_or(d));
    match run(&arg(0, DEFAULT_MEDIA), &arg(1, DEFAULT_XURDUMP), &arg(2, DEFAULT_SCHEMA)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("audit: {e}");
            ExitCode::from(2)
        }
    }
}
