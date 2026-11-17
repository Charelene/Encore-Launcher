//! `xurdump pack <dump> <out> --ffmpeg <ffmpeg.exe>`: Encore's 360 asset pack, built from a 17559 dump on this PC. `<dump>` is the folder
//! the other commands filled (`xzp/` from `xurdump xzp|xex`, `snd/` with the dashboard's loose .xma files and `xurdump xact`'s
//! `dashbank/`). The pack holds the pictures Encore draws (icons, legend buttons, blades, tabs, key edges, stock gamer pictures, the
//! keyboard's pictures), every UI sound decoded to 16-bit WAV, the dash's cue table, and `manifest.json` (name, size, SHA-256). It is
//! never committed: players get it from the FH2MP mirror.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::json;

/// The pictures that go in, by file name.
fn wanted_picture(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.ends_with(".png")
        && (n.starts_with("ico_")
            || n.starts_with("legend_")
            || n.starts_with("blade_")
            || n.starts_with("tabon")
            || n.starts_with("taboff")
            || n == "edge.png"
            || n.starts_with("64_fffe07d1")
            || n.starts_with("32_fffe07d1")
            || [
                "a-button.png",
                "b-button.png",
                "x-button.png",
                "y-button.png",
                "gscore_white.png",
                "disabled-button.png",
            ]
            .contains(&n.as_str())
            || ["lb.png", "lt.png", "rb.png", "rt.png", "caps.png", "done.png"].contains(&n.as_str())
            || ["avatarsilhouette.png", "emptyicon.png", "livelogo.png"].contains(&n.as_str())
            // the notification's logo (notify.xur scr_Notification xenonLogo1: xam://xenonLogo.png)
            || n == "xenonlogo.png"
            // the hub tile's skin (skin.xur btn_LiveTile) and the page selector's glow
            || ["postcard_placeholder_glass.png", "hubslotshadow.png", "focus_state_white.png", "twist_glow.png"].contains(&n.as_str()))
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            walk(&p, out);
        } else {
            out.push(p);
        }
    }
}

type Manifest = BTreeMap<String, (u64, String)>;

fn put(out: &Path, manifest: &mut Manifest, rel: String, bytes: &[u8]) -> Result<(), String> {
    let p = out.join(&rel);
    std::fs::write(&p, bytes).map_err(|e| format!("{}: {e}", p.display()))?;
    manifest.insert(rel, (bytes.len() as u64, crate::sha256_hex(bytes)));
    Ok(())
}

pub fn build(dump: &Path, out: &Path, ffmpeg: &Path) -> Result<(), String> {
    let pics = out.join("pictures");
    let snds = out.join("sounds");
    for d in [&pics, &snds] {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let mut manifest: Manifest = BTreeMap::new();
    // pictures: dash packs first, then xam's, then the Guide's and the keyboard's; a name already taken keeps its first file
    let mut files = Vec::new();
    for (sub, short) in [
        ("xzp/dash", "dash"),
        ("xzp/$flash_xam", "xam"),
        ("xzp/$flash_hud", "hud"),
        ("xzp/$flash_huduiskin", "huduiskin"),
        ("xzp/vk", "vk"),
    ] {
        let mut v = Vec::new();
        walk(&dump.join(sub), &mut v);
        files.extend(v.into_iter().map(|p| (short, p)));
    }
    let mut taken: BTreeMap<String, String> = BTreeMap::new();
    for (short, f) in &files {
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        if !wanted_picture(&name)
            || f.components()
                .any(|c| c.as_os_str().to_string_lossy().contains('-') && c.as_os_str().len() == 5)
        {
            continue; // locale folders (de-de, fr-fr, ...) carry translated copies
        }
        let bytes = std::fs::read(f).map_err(|e| e.to_string())?;
        let hash = crate::sha256_hex(&bytes);
        let key = format!("{short}/{}", name.to_ascii_lowercase());
        match taken.get(&key) {
            Some(h) if *h == hash => continue,
            Some(_) => {
                println!("{short}: kept the first {name}; another file with that name differs ({})", f.display());
                continue;
            }
            None => {}
        }
        taken.insert(key, hash);
        std::fs::create_dir_all(pics.join(short)).map_err(|e| e.to_string())?;
        put(out, &mut manifest, format!("pictures/{short}/{name}"), &bytes)?;
    }
    // sounds, each decoded with ffmpeg, by where they come from: the dash bank's cues (sounds/cue), the dash's loose files
    // (sounds/dash), xam's shared ones (sounds/xam: sharedres://, xam://) and the Guide's (sounds/hud). The same name can be two
    // different sounds: the bank's btn_Focus cue is not sharedres://btn_Focus.xma.
    let mut sounds = Vec::new();
    for (sub, short) in [
        ("snd/dashbank", "cue"),
        ("snd/dash", "dash"),
        ("xzp/$flash_xam", "xam"),
        ("xzp/$flash_hud", "hud"),
    ] {
        let mut v = Vec::new();
        walk(&dump.join(sub), &mut v);
        sounds.extend(
            v.into_iter()
                .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("xma")))
                .map(|p| (short, p)),
        );
        std::fs::create_dir_all(snds.join(short)).map_err(|e| e.to_string())?;
    }
    // the 360 Guide's focus sound (the FH2MP Guide's Xbox 360 theme, b3e32d1: btn_focusG when the focus moves), which 17559 carries only
    // in the account-recovery guide's pack (snd/Guide.AccountRecovery); it is the HUD's, so it goes with xam's
    let focus_g = dump.join("snd/Guide.AccountRecovery/btn_focusG.xma");
    if focus_g.is_file() {
        sounds.push(("xam", focus_g));
    }
    let tmp = out.join(".tmp");
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    for (short, s) in sounds {
        let stem = s.file_stem().unwrap().to_string_lossy().to_string();
        let rel = format!("sounds/{short}/{stem}.wav");
        if manifest.contains_key(&rel) {
            continue;
        }
        let wav = tmp.join(format!("{short}-{stem}.wav"));
        let ok = Command::new(ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
            .arg(&s)
            .args(["-acodec", "pcm_s16le"])
            .arg(&wav)
            .status()
            .map_err(|e| format!("ffmpeg: {e}"))?
            .success();
        if !ok {
            println!("{}: ffmpeg could not decode it, left out", s.display());
            continue;
        }
        let bytes = std::fs::read(&wav).map_err(|e| e.to_string())?;
        put(out, &mut manifest, rel, &bytes)?;
    }
    let _ = std::fs::remove_dir_all(&tmp);
    let cues = std::fs::read(dump.join("snd/dashbank/cues.tsv")).map_err(|e| format!("cues.tsv (run `xurdump xact` first): {e}"))?;
    put(out, &mut manifest, "sounds/cue/cues.tsv".into(), &cues)?;
    let files: Vec<_> = manifest
        .iter()
        .map(|(n, (size, sha))| json!({"name": n, "size": size, "sha256": sha}))
        .collect();
    let doc = json!({"schema": 1, "source": "Xbox 360 dashboard 2.0.17559.0", "files": files});
    let text = serde_json::to_string_pretty(&doc).unwrap();
    std::fs::write(out.join("manifest.json"), &text).map_err(|e| e.to_string())?;
    println!("{} files, manifest sha256 {}", manifest.len(), crate::sha256_hex(text.as_bytes()));
    Ok(())
}
