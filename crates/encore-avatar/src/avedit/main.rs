//! avedit: an avatar editor in the manner of the Xbox 360 dashboard's (2.0.17559), on the readers in this
//! crate. What it shows comes from the avatar pack (encore_avatar::pack, built from the console's own files
//! by `xurdump avatar-pack`; nothing from a console is in this repository): the stock asset pack, XAM's
//! skeleton and random-avatar tables, and from AvatarEditor.xex its scenes' art, strings, colour palettes,
//! body-size steps and idle animations.
//!
//!   avedit [--pack <avatar pack folder>] [--avatar <manifest>] [--fonts <folder>]
//!       --pack defaults to ENCORE_AVATAR_DIR; --avatar is the 1000-byte manifest to start from and to write
//!       on Save and Exit (with the colour variants picked for items beside it in <manifest>.colours), by
//!       default avatar.bin in the working folder; without one, the editor starts at Choose New Avatar.
//!       --fonts is where Segoe UI Semibold (seguisb.ttf) is found, by default Windows' fonts folder; egui's
//!       own face is used without it.
//!   avedit --tour <out-dir> [same options]
//!       walks through the screens, saves a screenshot of each to <out-dir> and closes; nothing is saved.
//!   avedit --selftest <out-dir> [same options]
//!       loads everything, checks the manifest rules against the presets, renders the avatar, every item
//!       category's previews and the presets to PNGs in <out-dir>, and prints timings.

use eframe::egui;
use encore_avatar::editor::{data, edit, ui, work};
use encore_avatar::pack::{Files, Folder};
use encore_avatar::{avatar, png, shade};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut paths, files) = match data::Paths::from_args(&args).and_then(|p| Folder::open(&p.pack).map(|f| (p, f))) {
        Ok((p, f)) => (p, Arc::new(f) as Arc<dyn Files>),
        Err(e) => {
            eprintln!("avedit: {e}");
            return ExitCode::FAILURE;
        }
    };
    // --tour <dir>: walks the screens, saves a screenshot of each to <dir> and closes (starting from no avatar,
    // with nothing saved).
    let tour = args
        .iter()
        .position(|a| a == "--tour")
        .and_then(|i| args.get(i + 1))
        .map(std::path::PathBuf::from);
    if let Some(t) = &tour {
        let _ = std::fs::create_dir_all(t);
        paths.avatar = t.join("tour-avatar.bin");
    }
    if let Some(i) = args.iter().position(|a| a == "--selftest") {
        let out = args.get(i + 1).cloned().unwrap_or_else(|| ".".into());
        return match selftest(paths, files, Path::new(&out)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("avedit: {e}");
                ExitCode::FAILURE
            }
        };
    }
    let fonts = args
        .iter()
        .position(|a| a == "--fonts")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("WINDIR").map(|w| PathBuf::from(w).join("Fonts")));
    let data = match data::Data::load(paths, files) {
        Ok(d) => Arc::new(d),
        Err(e) => {
            eprintln!("avedit: {e}");
            return ExitCode::FAILURE;
        }
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 720.0])
            .with_min_inner_size([640.0, 360.0])
            .with_title("Avatar Editor"),
        ..Default::default()
    };
    let app = move |cc: &eframe::CreationContext<'_>| -> Result<Box<dyn eframe::App>, Box<dyn std::error::Error + Send + Sync>> {
        host_fonts(&cc.egui_ctx, fonts.as_deref());
        Ok(Box::new(ui::App::new(
            &cc.egui_ctx,
            cc.wgpu_render_state.as_ref(),
            data,
            tour,
            ui::PadFrom::Own(encore_avatar::editor::pad::Pad::new()),
            ui::SoundTo::Own,
        )))
    };
    match eframe::run_native("avedit", options, Box::new(app)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("avedit: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The host's face for the editor (the launcher gives its own): Segoe UI Semibold first in the Proportional family, when `dir` has it.
fn host_fonts(ctx: &egui::Context, dir: Option<&Path>) {
    let Some(b) = dir.and_then(|d| std::fs::read(d.join("seguisb.ttf")).ok()) else {
        return;
    };
    ctx.add_font(egui::epaint::text::FontInsert::new(
        "segoe",
        egui::FontData::from_owned(b),
        vec![egui::epaint::text::InsertFontFamily {
            family: egui::FontFamily::Proportional,
            priority: egui::epaint::text::FontPriority::Highest,
        }],
    ));
}

/// RGBA with transparency over the editor's green, as a PNG.
fn write_png(path: &Path, w: usize, h: usize, rgba: &[u8]) -> Result<(), String> {
    let mut out = rgba.to_vec();
    for px in out.chunks_mut(4) {
        let a = px[3] as u32;
        for (k, bg) in [110u32, 170, 60].iter().enumerate() {
            px[k] = ((px[k] as u32 * a + bg * (255 - a)) / 255) as u8;
        }
        px[3] = 255;
    }
    std::fs::write(path, png::rgba(w, h, &out)).map_err(|e| format!("{}: {e}", path.display()))
}

/// Pastes tiles (w x h each, RGBA) into a sheet `cols` wide.
fn sheet(tiles: &[(usize, usize, Vec<u8>)], cols: usize, w: usize, h: usize) -> (usize, usize, Vec<u8>) {
    let rows = tiles.len().div_ceil(cols).max(1);
    let (sw, sh) = (cols * w, rows * h);
    let mut img = vec![0u8; sw * sh * 4];
    for (i, (tw, th, t)) in tiles.iter().enumerate() {
        let (x0, y0) = ((i % cols) * w, (i / cols) * h);
        for y in 0..(*th).min(h) {
            for x in 0..(*tw).min(w) {
                let s = (y * tw + x) * 4;
                let d = ((y0 + y) * sw + x0 + x) * 4;
                img[d..d + 4].copy_from_slice(&t[s..s + 4]);
            }
        }
    }
    (sw, sh, img)
}

fn selftest(paths: data::Paths, files: Arc<dyn Files>, out: &Path) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let t0 = Instant::now();
    let data = Arc::new(data::Data::load(paths, files)?);
    let t = &data.toc;
    println!(
        "loaded in {:.0?}: {} records, {} strings, {} presets, {} animations",
        t0.elapsed(),
        t.count,
        data.strings.len(),
        data.presets.len(),
        data.clips.len()
    );
    println!("colour tables: {:?}", data.palettes.iter().map(|p| p.len()).collect::<Vec<_>>());
    println!("body size steps: width {:?}, height {:?}", data.steps[0], data.steps[1]);
    let mut names: Vec<_> = data
        .clips
        .values()
        .map(|c| format!("{} ({} frames, {} fps)", c.name, c.frames.len(), c.fps))
        .collect();
    names.sort();
    println!("editor animations: {}", names.join(", "));

    // The manifest rules against the console's own presets: ids rebuilt from the pack records, worn entries,
    // the second list, and every preset colour found in its tone's table.
    let mut bad = 0;
    for (k, m) in data.presets.iter().enumerate() {
        let mut check = |what: String, stored: &[u8], made: &[u8]| {
            if stored != made {
                bad += 1;
                println!("preset {k:02}: {what}: stored {stored:02x?}, made {made:02x?}");
            }
        };
        for o in (0x120..0x300).step_by(32) {
            if let Some(a) = avatar::stock(t, &m[o..o + 16]) {
                check(format!("entry at {o:#x} (#{})", a.index), &m[o..o + 32], &edit::entry(t, a.index));
            }
        }
        for s in 0..3 {
            if let Some(i) = edit::shape(m, t, s) {
                check(format!("shape {s}"), &m[0x0c + 16 * s..0x1c + 16 * s], &avatar::id_of(t, i));
            }
        }
        for s in 0..6 {
            if let Some(i) = edit::face(m, t, s) {
                let o = 0x3c + 32 * s;
                check(format!("face slot {s}"), &m[o..o + 16], &avatar::id_of(t, i));
            }
        }
        let mut m2 = m.clone();
        edit::set_worn(&mut m2, t, &edit::worn(m));
        check("worn lists rewritten".into(), &m[0x160..0x3e8], &m2[0x160..0x3e8]);
        // A colour a preset carries must be one its table offers, for the parts the avatar has: the skin, lip,
        // eye, eyebrow and hair tones are always shown. The eye shadow (face slot 4), facial hair (3) and facial
        // feature (5) tones are only when that part is worn - the console's own preset 05 keeps ffb07e29 as its
        // facial hair colour and wears none, and that colour is in none of the eighteen tables.
        for tone in 0..8 {
            let slot = match tone {
                5 => Some(4),
                6 => Some(3),
                7 => Some(5),
                _ => None,
            };
            if let Some(slot) = slot {
                if edit::face(m, t, slot).is_none() {
                    continue;
                }
            }
            let c = edit::tone(m, tone);
            if !data.palettes[tone].contains(&c) {
                println!("preset {k:02}: tone {tone} {c:08x} is not in table {tone}");
                bad += 1;
            }
        }
        if edit::tone(m, 7) != edit::tone(m, 8) {
            println!("preset {k:02}: facial feature tones differ");
        }
    }
    println!("presets: {} differences", bad);

    // The head's face-layer texture coordinates per side of the face (x < 0, x > 0), per UV set.
    let hb = work::build(&data, &mut avatar::Cache::default(), 0, &data.presets[0], &avatar::Look::default());
    if let Some(head) = hb.parts.iter().find(|p| p.mask == 1) {
        for k in 0..6 {
            let mut r = [[f32::MAX, f32::MIN, f32::MAX, f32::MIN]; 2];
            for v in &head.verts {
                if let Some(c) = v.uv.get(k) {
                    if c[0] < -0.01 || c[0] > 1.01 || c[1] < -0.01 || c[1] > 1.01 {
                        continue;
                    }
                    let s = if v.pos[0] < 0.0 { 0 } else { 1 };
                    r[s] = [r[s][0].min(c[0]), r[s][1].max(c[0]), r[s][2].min(c[1]), r[s][3].max(c[1])];
                }
            }
            println!(
                "head uv{k}: x<0 u {:.2}..{:.2} v {:.2}..{:.2} | x>0 u {:.2}..{:.2} v {:.2}..{:.2}",
                r[0][0], r[0][1], r[0][2], r[0][3], r[1][0], r[1][1], r[1][2], r[1][3]
            );
        }
    }

    // Which way the look poses turn the head (bone 19): forward is +z, the screen's right +x.
    for (name, r) in [("left", 29usize), ("right", 31), ("up", 32), ("down", 28)] {
        if let Some(c) = data.record_clip(r) {
            let pose = c.pose(0.0);
            let n = data.bones.len();
            let rot: Vec<_> = (0..n).map(|i| pose.get(i).map(|p| p.1).unwrap_or([0.0, 0.0, 0.0, 1.0])).collect();
            let dt: Vec<_> = (0..n).map(|i| pose.get(i).map(|p| p.0).unwrap_or([0.0; 3])).collect();
            let posed = encore_avatar::skeleton::pose_scaled(&data.bones, &rot, &dt, &vec![[1.0; 3]; 72], 1.0);
            let mm = posed[19].0;
            println!("look {name}: head forward ({:.2}, {:.2}, {:.2})", mm[0][2], mm[1][2], mm[2][2]);
        }
    }

    // The avatar as the editor shows it: built, posed in an idle frame, one camera view.
    let mut cache = avatar::Cache::default();
    let m = &data.presets[0];
    let tb = Instant::now();
    let b = work::build(&data, &mut cache, 1, m, &avatar::Look::default());
    if let Some(e) = &b.err {
        return Err(e.clone());
    }
    let first = tb.elapsed();
    let tb = Instant::now();
    let b = work::build(&data, &mut cache, 2, m, &avatar::Look::default());
    println!(
        "build: {:.0?} first, {:.1?} cached; {} parts, bounds {:?}",
        first,
        tb.elapsed(),
        b.parts.len(),
        b.full
    );
    let idle = data.clips.get("idle_n_look_up").cloned().ok_or("no idle_n_look_up animation")?;
    let pose = idle.pose(2.0);
    let (w, h) = edit::size(m);
    let size = work::Size::new(w, h, edit::female(m));
    let s = 1.25;
    let (lo, hi) = b.full;
    let ppm = 470.0 / (hi[1] - lo[1]);
    let view = shade::View {
        yaw: 0.0,
        look: [(lo[0] + hi[0]) / 2.0, lo[1], (lo[2] + hi[2]) / 2.0],
        ppm: ppm * s,
        at_x: 300.0 * s,
        at_y: (612.0 - 20.0) * s,
        w: (600.0 * s) as usize,
        h: (680.0 * s) as usize,
    };
    let tr = Instant::now();
    let mut rgba = Vec::new();
    for _ in 0..5 {
        let posed = work::pose_parts(&data, &b.parts, Some(&pose), &size);
        rgba = shade::render_view(&posed, &view, 2);
    }
    println!("posed frame {}x{}: {:.1?} each", view.w, view.h, tr.elapsed() / 5);
    write_png(&out.join("avatar.png"), view.w, view.h, &rgba)?;

    // Previews: the first six items of every category for this avatar.
    let idle_pose = Arc::new(idle.pose(0.0));
    let look = avatar::Look::default();
    let mut tiles = Vec::new();
    let tp = Instant::now();
    let mut n = 0;
    for cat in ui::CATS {
        let items = data.items(cat.pred, edit::body(m));
        print!("{} ({}):", data.s(cat.title), items.len());
        for k in 0..6 {
            match items.get(k) {
                Some(&i) => {
                    let shot = ui::shot_for(&data, m, &look, &idle_pose, cat, i);
                    let img = work::shoot(&data, &mut cache, &shot);
                    print!(" \"{}\"", data.name(i));
                    tiles.push((shot.w, shot.h, img));
                    n += 1;
                }
                None => tiles.push((120, 120, vec![0; 120 * 120 * 4])),
            }
        }
        println!();
    }
    println!("{n} previews in {:.0?}", tp.elapsed());
    let (sw, sh, img) = sheet(&tiles, 6, 120, 120);
    write_png(&out.join("previews.png"), sw, sh, &img)?;

    // The presets as Choose New Avatar shows them.
    let mut tiles = Vec::new();
    for pm in &data.presets {
        let (w, h) = edit::size(pm);
        let shot = work::Shot {
            key: 0,
            m: pm.clone(),
            look: avatar::Look::default(),
            pose: Some(idle_pose.clone()),
            size: (w, h, edit::female(pm)),
            framing: work::Framing::Stand { yaw: 0.0, metres: 2.0 },
            mirror: false,
            w: 260,
            h: 400,
        };
        tiles.push((260, 400, work::shoot(&data, &mut cache, &shot)));
    }
    let (sw, sh, img) = sheet(&tiles, 6, 260, 400);
    write_png(&out.join("presets.png"), sw, sh, &img)?;
    // The pictures a saved avatar goes out with, for the first preset.
    if let Some(pm) = data.presets.first() {
        let (body, head) = work::portraits(&data, pm, &avatar::Look::default());
        let (bw, bh) = work::BODY_PICTURE;
        let hs = work::HEAD_PICTURE;
        for (file, w, h, rgba) in [("portrait-body.png", bw, bh, &body), ("portrait-head.png", hs, hs, &head)] {
            std::fs::write(out.join(file), png::rgba(w, h, rgba)).map_err(|e| format!("{file}: {e}"))?;
        }
    }
    println!(
        "wrote avatar.png, previews.png, presets.png, portrait-body.png, portrait-head.png to {}",
        out.display()
    );
    Ok(())
}
