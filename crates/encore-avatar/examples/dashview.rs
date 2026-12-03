//! `cargo run -p encore-avatar --example dashview -- --pack <avatar pack> --avatar <avatar.bin> <out dir>`
//!
//! Renders a saved avatar through the two cameras the Xbox 360 dashboard's XuiAvatar control uses (dash.xex 17559, FUN_9276d698):
//! the custom view of the Me and friend slots (eye (-1.435, 0.89, 3.4645), focus (0, 0.89, 0), 45 degrees) and the default view
//! (every other dash avatar). Pictures are RGBA over transparency, square, the control's box times `--scale` (2 unless given).
//!
//! `--control`: also the avatar's moving pictures as sheets of frames (ten to a row), cropped to one box per camera: its default
//! animation (Generic Stand 0, toc record 3, looping), the right-stick Look blend (the 3 x 3 Creator Look clips, records 28-36, at
//! seven by seven stick positions) and the R3 wave (record 7). `--preset <n>` renders the pack's n-th starter avatar instead.
use std::path::PathBuf;
use std::sync::Arc;

use encore_avatar::editor::data::{Clip, Data, LOOKS, Paths, Pose, blend};
use encore_avatar::editor::{edit, work};
use encore_avatar::pack::{Files, Folder};
use encore_avatar::{avatar, png, shade};

/// The right stick's Look blend (XuiAvatar's user control, dash.xex FUN_92771978; the editor's look_pose): the stick, scaled down to
/// length 1 when longer, picks up or down by y and the avatar's left or right by x, and blends the Look clips at one time.
fn look(looks: &[Arc<Clip>], t: f32, x: f32, y: f32) -> Pose {
    let (mut x, mut y) = (x, y);
    let mag = (x * x + y * y).sqrt();
    if mag > 1.0 {
        x /= mag;
        y /= mag;
    }
    let at = |k: usize| looks[k].pose(t);
    let (v, h, corner) = match (x >= 0.0, y >= 0.0) {
        (true, true) => (1, 3, 5),
        (false, true) => (1, 4, 6),
        (true, false) => (2, 3, 7),
        (false, false) => (2, 4, 8),
    };
    let centre = blend(&at(0), &at(v), y.abs());
    let side = blend(&at(h), &at(corner), y.abs());
    blend(&centre, &side, x.abs())
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let paths = Paths::from_args(&args)?;
    let out = PathBuf::from(args.last().ok_or("an output folder")?);
    let scale: usize = args
        .iter()
        .position(|a| a == "--scale")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(2);
    let files = Arc::new(Folder::open(&paths.pack)?) as Arc<dyn Files>;
    let avatar_file = paths.avatar.clone();
    let data = Data::load(paths, files)?;
    // --preset <n>: the pack's n-th starter avatar instead of the saved one (the dash's own Mini Creator list), pictures named -p<n>
    let preset: Option<usize> = args
        .iter()
        .position(|a| a == "--preset")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse().ok());
    let mut look_colours = avatar::Look::default();
    let m = match preset {
        Some(n) => data.presets.get(n).cloned().ok_or_else(|| format!("no preset {n}"))?,
        None => {
            let colours = PathBuf::from(format!("{}.colours", avatar_file.display()));
            if let Ok(s) = std::fs::read_to_string(&colours) {
                for l in s.lines() {
                    let mut it = l.split_whitespace().filter_map(|v| v.parse::<usize>().ok());
                    if let (Some(a), Some(b)) = (it.next(), it.next()) {
                        look_colours.palettes.insert(a, b);
                    }
                }
            }
            std::fs::read(&avatar_file).map_err(|e| format!("{}: {e}", avatar_file.display()))?
        }
    };
    let tag = preset.map(|n| format!("-p{n}")).unwrap_or_default();
    let size = edit::size(&m);
    let female = edit::female(&m);
    let mut cache = avatar::Cache::default();
    let built = work::build(&data, &mut cache, 0, &m, &look_colours);
    let stand = data.record_clip(3).ok_or("no Generic Stand 0 (record 3)")?;
    let sz = work::Size::new(size.0, size.1, female);
    let posed = |p: &Pose| work::pose_parts(&data, &built.parts, Some(p), &sz);
    let parts = posed(&stand.pose(0.0));
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let (lo, hi) = shade::bounds(&parts);
    println!(
        "avatar: {:.3} m tall (y {:.3} .. {:.3}), x {:.3} .. {:.3}, z {:.3} .. {:.3}",
        hi[1] - lo[1],
        lo[1],
        hi[1],
        lo[0],
        hi[0],
        lo[2],
        hi[2]
    );
    let n = 668 * scale;
    let custom = shade::Camera::custom([-1.435, 0.89, 3.4645], [0.0, 0.89, 0.0], [0.0, 1.0, 0.0], n, n);
    let n2 = 744 * scale;
    let default = shade::Camera::default_view(n2, n2);
    for (name, cam) in [("dash-custom-668", custom), ("dash-default-744", default)] {
        let t0 = std::time::Instant::now();
        let img = shade::render_camera(&parts, &cam, 2, 8);
        let file = out.join(format!("{name}{tag}.png"));
        std::fs::write(&file, png::rgba(cam.w, cam.h, &img)).map_err(|e| e.to_string())?;
        println!("{} {}x{} in {:.1?}", file.display(), cam.w, cam.h, t0.elapsed());
    }
    if !args.iter().any(|a| a == "--control") {
        return Ok(());
    }

    // the moving pictures: ten frames a second of the default animation (its 5.35 s loop), of the wave once, and the look grid
    let looks: Vec<Arc<Clip>> = LOOKS.iter().filter_map(|&r| data.record_clip(r)).collect();
    if looks.len() != 9 {
        return Err("the nine Creator Look clips (records 28-36) are not all in the pack".into());
    }
    let wave = data.record_clip(7).ok_or("no Generic Wave (record 7)")?;
    let loop_len = (stand.frames.len() as f32 / stand.fps * 10.0).floor() as usize;
    let stand_poses: Vec<Pose> = (0..loop_len).map(|k| stand.pose(k as f32 * 0.1)).collect();
    let wave_len = (wave.duration() * 10.0).ceil() as usize + 1;
    let wave_poses: Vec<Pose> = (0..wave_len).map(|k| wave.pose(k as f32 * 0.1)).collect();
    // seven by seven stick positions, x from -1 to 1 left to right and y from 1 to -1 top to bottom
    let look_poses: Vec<Pose> = (0..49)
        .map(|k| look(&looks, 0.0, -1.0 + (k % 7) as f32 / 3.0, 1.0 - (k / 7) as f32 / 3.0))
        .collect();
    println!(
        "stand: {loop_len} frames ({} frames at {:.1} fps), wave: {wave_len} frames ({:.2} s), look: 49 frames",
        stand.frames.len(),
        stand.fps,
        wave.duration()
    );
    // --idles <records>: the random idles (dash: Generic Idle 1-12, records 165 270 385 830 974 976 981 986 987 1088 1089 1090), each
    // once at ten frames a second; --friend: only the default animation and those (a friend's avatar has no user control)
    let idles: Vec<usize> = args
        .iter()
        .position(|a| a == "--idles")
        .and_then(|i| args.get(i + 1))
        .map(|s| s.split(',').filter_map(|v| v.parse().ok()).collect())
        .unwrap_or_default();
    let friend = args.iter().any(|a| a == "--friend");
    let only: Option<String> = args.iter().position(|a| a == "--camera").and_then(|i| args.get(i + 1)).cloned();
    let mut idle_poses: Vec<(usize, Vec<Pose>)> = Vec::new();
    for r in &idles {
        let c = data.record_clip(*r).ok_or_else(|| format!("no record {r}"))?;
        let len = (c.duration() * 10.0).ceil() as usize + 1;
        println!("idle {r}: {len} frames ({:.2} s)", c.duration());
        idle_poses.push((*r, (0..len).map(|k| c.pose(k as f32 * 0.1)).collect()));
    }
    let cams = [
        (
            "dash-custom-668",
            shade::Camera::custom([-1.435, 0.89, 3.4645], [0.0, 0.89, 0.0], [0.0, 1.0, 0.0], 668, 668),
        ),
        ("dash-default-744", shade::Camera::default_view(744, 744)),
    ];
    for (name, cam) in cams {
        if only.as_deref().is_some_and(|o| !name.contains(o)) {
            continue;
        }
        let mut sets: Vec<(String, &Vec<Pose>)> = vec![("stand".to_string(), &stand_poses)];
        if !friend {
            sets.push(("wave".to_string(), &wave_poses));
            sets.push(("look".to_string(), &look_poses));
        }
        for (r, p) in &idle_poses {
            sets.push((format!("idle{r}"), p));
        }
        let shots: Vec<Vec<Vec<u8>>> = sets
            .iter()
            .map(|(_, poses)| poses.iter().map(|p| shade::render_camera(&posed(p), &cam, 2, 8)).collect())
            .collect();
        // one crop for all three sheets of a camera: where the figure ever is
        let (mut x0, mut y0, mut x1, mut y1) = (cam.w, cam.h, 0usize, 0usize);
        for img in shots.iter().flatten() {
            for y in 0..cam.h {
                for x in 0..cam.w {
                    if img[(y * cam.w + x) * 4 + 3] > 8 {
                        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                    }
                }
            }
        }
        let (x0, y0) = (x0.saturating_sub(6), y0.saturating_sub(6));
        let (x1, y1) = ((x1 + 6).min(cam.w - 1), (y1 + 6).min(cam.h - 1));
        let (cw, ch) = (x1 - x0 + 1, y1 - y0 + 1);
        for ((what, _), frames) in sets.iter().zip(&shots) {
            // ten frames to a row, as many rows as it takes
            let cols = 10.min(frames.len());
            let rows = frames.len().div_ceil(cols);
            let (sw, sh) = (cw * cols, ch * rows);
            let mut sheet = vec![0u8; sw * sh * 4];
            for (k, img) in frames.iter().enumerate() {
                let (r, c) = (k / cols, k % cols);
                for y in 0..ch {
                    let src = ((y0 + y) * cam.w + x0) * 4;
                    let dst = ((r * ch + y) * sw + c * cw) * 4;
                    sheet[dst..dst + cw * 4].copy_from_slice(&img[src..src + cw * 4]);
                }
            }
            let file = out.join(format!("{name}{tag}-{what}.png"));
            std::fs::write(&file, png::rgba(sw, sh, &sheet)).map_err(|e| e.to_string())?;
            println!("{} {} frames in {cols} columns", file.display(), frames.len());
        }
        println!("{name}{tag}: frame {cw}x{ch}, cropped at ({x0}, {y0}) of the {}x{} box", cam.w, cam.h);
    }
    Ok(())
}
