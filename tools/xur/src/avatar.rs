//! `xurdump avatar-pack <dump> <out> --toc <AvatarAssetPack.toc> --ffmpeg <ffmpeg>`: Encore's avatar pack, what the avatar editor
//! reads (encore_avatar::pack lists its files), built from a 17559 dump on this PC. `<dump>` is the folder `xurdump pack` reads (its
//! `xzp/dash` gives the button legend pictures), with the modules `xurdump xex` unpacked into `<dump>/all/x` (`--modules <dir>` for
//! another place): AvatarEditor (its MEDIA and its image), $flash_xam (XAM's image) and Guide.AvatarMiniCreator (the presets). The
//! stock asset pack (AvatarAssetPack.toc) is not in a dashboard dump and comes from `--toc`. Sounds are decoded here, so players need
//! no ffmpeg; the tables are cut out of the two images by encore_avatar::pack::cut, so no executable goes in. Never committed: players
//! get the pack from the FH2MP mirror (encore_core::x360::AVATAR).

use std::path::{Path, PathBuf};
use std::process::Command;

use encore_avatar::pack as names;

use crate::pack::{Manifest, put, seal, walk};

/// The legend pictures the editor draws (ui.rs: "dash/Legend_A.png" ..), from the dashboard's packs.
const LEGEND: [&str; 3] = ["Legend_A.png", "Legend_B.png", "Legend_Y.png"];

fn read(p: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))
}

/// The files directly in `dir` (not its locale folders), sorted.
fn files_in(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    v.sort();
    Ok(v)
}

fn ext_is(p: &Path, ext: &str) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

/// `rel` under `out`, its folder made first.
fn put_in(out: &Path, manifest: &mut Manifest, rel: String, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = out.join(&rel).parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    put(out, manifest, rel, bytes)
}

pub fn build(dump: &Path, modules: &Path, toc: &Path, out: &Path, ffmpeg: &Path) -> Result<(), String> {
    let editor_dir = modules.join("AvatarEditor");
    let media = editor_dir.join("AvatarEditor.xex.MEDIA");
    let mut manifest = Manifest::new();
    // a folder of its own: anything already there would be read as part of the pack by avedit --pack
    if std::fs::read_dir(out).is_ok_and(|mut d| d.next().is_some()) {
        return Err(format!("{} is not empty: build the avatar pack into a new folder", out.display()));
    }
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;

    put_in(out, &mut manifest, names::TOC.into(), &read(toc)?)?;

    // MEDIA: the string table, the editor's own animations and its pictures
    let (mut clips, mut pictures) = (0, 0);
    for f in files_in(&media)? {
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        let keep = if name.eq_ignore_ascii_case("Strings.xus") {
            true
        } else if ext_is(&f, "MsLiveAvatarAsset") {
            clips += 1;
            true
        } else if ext_is(&f, "png") || ext_is(&f, "jpg") {
            pictures += 1;
            true
        } else {
            false
        };
        if keep {
            put_in(out, &mut manifest, format!("{}{name}", names::MEDIA), &read(&f)?)?;
        }
    }

    // the sounds, decoded as they are (16-bit PCM at their own rate and channels); -bitexact keeps ffmpeg's name out of the files
    let tmp = out.join(".tmp");
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let mut sounds = 0;
    for f in files_in(&media)?.into_iter().filter(|f| ext_is(f, "xma")) {
        let stem = f.file_stem().unwrap().to_string_lossy().to_string();
        let wav = tmp.join(format!("{stem}.wav"));
        let ok = Command::new(ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
            .arg(&f)
            .args(["-map_metadata", "-1", "-bitexact", "-acodec", "pcm_s16le"])
            .arg(&wav)
            .status()
            .map_err(|e| format!("ffmpeg ({}): {e}", ffmpeg.display()))?
            .success();
        if !ok {
            return Err(format!("{}: ffmpeg could not decode it", f.display()));
        }
        put_in(out, &mut manifest, format!("{}{stem}.wav", names::SOUNDS), &read(&wav)?)?;
        sounds += 1;
    }
    let _ = std::fs::remove_dir_all(&tmp);

    // the presets
    let presets_dir = modules.join("Guide.AvatarMiniCreator").join("Guide.AvatarMiniCreator.xex.avatarmc");
    for k in 0..names::PRESET_COUNT {
        let file = format!("avatar_metadata{k:02}.bin");
        let b = read(&presets_dir.join(&file))?;
        if b.len() != encore_avatar::manifest::SIZE {
            return Err(format!("{file} is {} bytes, not a 1000-byte manifest", b.len()));
        }
        put_in(out, &mut manifest, format!("{}{file}", names::PRESETS), &b)?;
    }

    // the legend pictures, the first of each name in the dashboard's packs (locale folders left out)
    let mut dash = Vec::new();
    walk(&dump.join("xzp").join("dash"), &mut dash);
    for want in LEGEND {
        let f = dash
            .iter()
            .filter(|p| {
                !p.components()
                    .any(|c| c.as_os_str().to_string_lossy().contains('-') && c.as_os_str().len() == 5)
            })
            .find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(want)))
            .ok_or(format!(
                "{want} is not in {} (run `xurdump xzp|xex` for the dash first)",
                dump.join("xzp/dash").display()
            ))?;
        put_in(out, &mut manifest, format!("{}{want}", names::DASH_PICTURES), &read(f)?)?;
    }

    // the tables, cut out of the two images
    let xam = read(&modules.join("$flash_xam").join("xam.xex.image"))?;
    let editor = read(&editor_dir.join("AvatarEditor.xex.image"))?;
    for (name, bytes) in encore_avatar::pack::cut(&xam, &editor)? {
        put_in(out, &mut manifest, name.into(), &bytes)?;
    }

    println!(
        "{clips} animations, {pictures} pictures, {sounds} sounds, {} presets, {} legend pictures",
        names::PRESET_COUNT,
        LEGEND.len()
    );
    seal(out, &manifest, "Xbox 360 dashboard 2.0.17559.0 avatar editor")
}
