//! `cargo run --release -p encore-avatar --example live_bench -- --pack <avatar pack> --avatar <avatar.bin> [--frames N] [--threads K] [--check]`
//!
//! What one picture of the dash's live avatar (crates/encore-launcher/src/liveavatar.rs, the Social page's Me slot) costs, stage by
//! stage, on this PC: the pose of the default animation (Generic Stand 0), the skinning of the figure to it, and the render of the
//! 330 x 480 part of the dash's 668 box the figure fills, drawn twice as large each way and filtered down. It plays the animation at
//! sixty pictures a second of its own time (not the clock's), so the figures are what the loop spends, whatever it paces itself to.
//! The pack is the avatar pack in the launcher's cache (`ENCORE_AVATAR_DIR` or `--pack`); nothing of it is written anywhere.
//!
//! `--check` (built with `--features reference`): each of the first `--frames` pictures is also drawn as it was drawn before the render was
//! made faster (shade::reference: every triangle shaded in turn, the figure copied for each pose), and the two must be the same bytes.
use std::sync::Arc;
use std::time::{Duration, Instant};

use encore_avatar::editor::data::{Data, Paths};
use encore_avatar::editor::{edit, work};
use encore_avatar::pack::{Files, Folder};
use encore_avatar::{avatar, shade};

/// The part of the dash's 668 x 668 box a figure ever fills (liveavatar.rs REGION) and the box.
const REGION: [usize; 4] = [170, 110, 330, 480];
const BOX: usize = 668;

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// mean, median, 95th percentile and worst, in milliseconds
fn summary(mut v: Vec<f64>) -> String {
    v.sort_by(|a, b| a.total_cmp(b));
    let mean = v.iter().sum::<f64>() / v.len().max(1) as f64;
    let at = |q: f64| v[((v.len() as f64 - 1.0) * q) as usize];
    format!(
        "min {:6.2}  mean {mean:6.2}  p50 {:6.2}  p95 {:6.2}  max {:6.2}",
        v[0],
        at(0.5),
        at(0.95),
        v[v.len() - 1]
    )
}

/// What the pieces of a sample's shading cost, one at a time (`--micro`; no pack needed): the libm calls it makes and the texture taps.
fn micro() {
    use std::hint::black_box;
    let n = 4_000_000u32;
    let unit = |i: u32| (i.wrapping_mul(2654435761) >> 8) as f32 / 16777216.0;
    let report = |what: &str, t: Instant, acc: f32| {
        println!("{what:<34} {:7.1} ns each   ({acc:e})", t.elapsed().as_secs_f64() * 1e9 / n as f64);
    };
    let t = Instant::now();
    let mut acc = 0.0f32;
    for i in 0..n {
        acc += black_box(unit(i) * 1000.0 - 500.0).floor();
    }
    report("f32::floor", t, acc);
    let t = Instant::now();
    acc = 0.0;
    for i in 0..n {
        acc += black_box(unit(i)).powf(black_box(2.5));
    }
    report("f32::powf(x, 2.5)", t, acc);
    let t = Instant::now();
    acc = 0.0;
    for i in 0..n {
        let x = black_box(unit(i)) + 0.1;
        acc += 1.0 / x.sqrt();
    }
    report("1 / f32::sqrt", t, acc);
    let tex = |w: usize, h: usize, border: bool| shade::Tex {
        w,
        h,
        rgba: Arc::new((0..w * h * 4).map(|i| (i.wrapping_mul(131) >> 3) as u8).collect()),
        border,
        layers: 1,
    };
    for (w, h, what) in [
        (64usize, 64usize, "Tex::sample, 64 x 64"),
        (512, 512, "Tex::sample, 512 x 512"),
        (1024, 1024, "Tex::sample, 1024 x 1024"),
    ] {
        let t0 = tex(w, h, false);
        let t = Instant::now();
        acc = 0.0;
        for i in 0..n {
            let (u, v) = (unit(i), unit(i ^ 0x5bd1e995));
            acc += t0.sample(black_box(u), black_box(v))[0];
        }
        report(what, t, acc);
    }
    // a head's albedo (six face layers) and a body's (colour, intensity and decal), on 512 x 512 textures
    let head = shade::Mat::Head {
        tex: [0, 1, 2, 3, 4, 5].map(|_| Some(tex(512, 512, true))),
        tones: [[0.8, 0.6, 0.5]; 9],
        side: 0,
        rim: [0.3, 0.2, 0.2, 2.0],
    };
    let body = shade::Mat::Body {
        colour: Some(tex(512, 512, false)),
        intensity: Some(tex(512, 512, false)),
        decal: Some(tex(512, 512, true)),
        cc: [[0.9, 0.2, 0.1], [0.1, 0.8, 0.3], [0.2, 0.3, 0.9]],
        reflect: None,
        transparency: None,
        env: None,
        rim: [0.2, 0.3, 0.4, 2.5],
    };
    for (m, what) in [(&head, "albedo of a head (6 taps)"), (&body, "albedo of a body (3 taps)")] {
        let t = Instant::now();
        acc = 0.0;
        for i in 0..n {
            let uv = [[unit(i), unit(i ^ 7)]; 6];
            acc += shade::albedo(m, &uv, [1.0; 3], 1.0)[0];
        }
        report(what, t, acc);
    }
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--micro") {
        micro();
        return Ok(());
    }
    let num = |n: &str, d: usize| {
        args.iter()
            .position(|a| a == n)
            .and_then(|i| args.get(i + 1))
            .and_then(|s| s.parse().ok())
            .unwrap_or(d)
    };
    let frames = num("--frames", 240);
    let threads = num(
        "--threads",
        (std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2) / 2).clamp(1, 4),
    );
    let paths = Paths::from_args(&args)?;
    let files = Arc::new(Folder::open(&paths.pack)?) as Arc<dyn Files>;
    let avatar_file = paths.avatar.clone();
    let data = Data::load(paths, files)?;
    let colours = std::path::PathBuf::from(format!("{}.colours", avatar_file.display()));
    let mut look = avatar::Look::default();
    for l in std::fs::read_to_string(&colours).unwrap_or_default().lines() {
        let mut it = l.split_whitespace().filter_map(|v| v.parse::<usize>().ok());
        if let (Some(a), Some(b)) = (it.next(), it.next()) {
            look.palettes.insert(a, b);
        }
    }
    let m = std::fs::read(&avatar_file).map_err(|e| format!("{}: {e}", avatar_file.display()))?;
    let size = edit::size(&m);
    let female = edit::female(&m);
    let mut cache = avatar::Cache::default();
    let built = work::build(&data, &mut cache, 0, &m, &look);
    let verts: usize = built.parts.iter().map(|p| p.verts.len()).sum();
    let tris: usize = built.parts.iter().map(|p| p.tris.len()).sum();
    println!(
        "avatar: {} parts, {verts} vertices, {tris} triangles; {threads} render threads, {frames} pictures",
        built.parts.len()
    );
    let sz = work::Size::new(size.0, size.1, female);
    let stand = data.record_clip(3).ok_or("no Generic Stand 0 (record 3)")?;
    let cam = shade::Camera::custom([-1.435, 0.89, 3.4645], [0.0, 0.89, 0.0], [0.0, 1.0, 0.0], BOX, BOX);
    let mut posing = work::Posing::new(&shade::without_empty_layers(&built.parts));

    if args.iter().any(|a| a == "--hash") {
        // a hash of every byte of the first `--frames` pictures (FNV-1a), to put beside the same from the renderer at another commit: the
        // two are the same pictures when the numbers are
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for k in 0..frames {
            let pose = stand.pose(k as f32 * 0.37 % stand.duration().max(0.1));
            for b in shade::render_camera_region(posing.pose(&data, Some(&pose), &sz), &cam, REGION, 2, threads) {
                h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
            }
        }
        println!("hash {h:016x} of {frames} pictures");
        return Ok(());
    }

    if args.iter().any(|a| a == "--parts") {
        // what each part of the figure is made of and what drawing it alone costs on one thread
        // a texture as its size, a b for a transparent border, and the share of its texels with any alpha (0% is a layer that is empty)
        let dims = |t: &Option<shade::Tex>| {
            t.as_ref().map_or("-".to_string(), |t| {
                let some = t.rgba.chunks(4).filter(|p| p[3] > 0).count() * 100 / (t.w * t.h * t.layers.max(1)).max(1);
                format!("{}x{}{} {}%", t.w, t.h, if t.border { "b" } else { "" }, some)
            })
        };
        let parts = posing.pose(&data, Some(&stand.pose(0.5)), &sz).to_vec();
        for (i, p) in parts.iter().enumerate() {
            let what = match &p.mat {
                shade::Mat::Body {
                    colour,
                    intensity,
                    decal,
                    reflect,
                    transparency,
                    env,
                    ..
                } => format!(
                    "body colour {} intensity {} decal {} env {}{}{}",
                    dims(colour),
                    dims(intensity),
                    dims(decal),
                    dims(env),
                    if reflect.is_some() { " shiny" } else { "" },
                    if transparency.is_some() { " transparent" } else { "" }
                ),
                shade::Mat::Head { tex, .. } => format!("head {}", tex.iter().map(dims).collect::<Vec<_>>().join(" ")),
            };
            let one = std::slice::from_ref(p);
            let covered = shade::render_camera_region(one, &cam, REGION, 2, 1)
                .chunks(4)
                .filter(|p| p[3] > 0)
                .count();
            let t = Instant::now();
            for _ in 0..20 {
                std::hint::black_box(shade::render_camera_region(one, &cam, REGION, 2, 1));
            }
            println!(
                "part {i}: {:5} verts {:5} tris, covers {covered:6} of 158400 pixels, {:6.2} ms alone (1 thread); {what}",
                p.verts.len(),
                p.tris.len(),
                ms(t.elapsed()) / 20.0
            );
        }
        return Ok(());
    }

    if args.iter().any(|a| a == "--check") {
        #[cfg(feature = "reference")]
        {
            let mut covered = 0usize;
            for k in 0..frames {
                let pose = stand.pose(k as f32 * 0.37 % stand.duration().max(0.1));
                let was = shade::reference::render_camera_region(&work::pose_parts(&data, &built.parts, Some(&pose), &sz), &cam, REGION, 2, threads);
                let now = shade::render_camera_region(posing.pose(&data, Some(&pose), &sz), &cam, REGION, 2, threads);
                if now != was {
                    return Err(format!("picture {k} is not the one drawn as it was"));
                }
                covered = now.chunks(4).filter(|p| p[3] > 0).count();
            }
            println!(
                "check: {frames} pictures, each the same bytes as drawn as it was ({covered} of {} samples covered in the last)",
                REGION[2] * REGION[3]
            );
            return Ok(());
        }
        #[cfg(not(feature = "reference"))]
        return Err(
            "--check needs the reference feature: cargo run --release -p encore-avatar --features reference --example live_bench -- --check ..."
                .into(),
        );
    }

    // warm up: the first pictures page the textures in
    for k in 0..8 {
        let _ = shade::render_camera_region(posing.pose(&data, Some(&stand.pose(k as f32 / 60.0)), &sz), &cam, REGION, 2, threads);
    }
    let (mut pose_t, mut skin_t, mut render_t, mut all_t) = (vec![], vec![], vec![], vec![]);
    for k in 0..frames {
        let t = k as f32 / 60.0;
        let t0 = Instant::now();
        let pose = stand.pose(t % stand.duration().max(0.1));
        let t1 = Instant::now();
        let parts = posing.pose(&data, Some(&pose), &sz);
        let t2 = Instant::now();
        let rgba = shade::render_camera_region(parts, &cam, REGION, 2, threads);
        let t3 = Instant::now();
        std::hint::black_box(&rgba);
        drop(rgba);
        let t4 = Instant::now();
        pose_t.push(ms(t1 - t0));
        skin_t.push(ms(t2 - t1));
        render_t.push(ms(t3 - t2));
        all_t.push(ms(t4 - t0));
    }
    println!("pose   (ms) {}", summary(pose_t));
    println!("skin   (ms) {}", summary(skin_t));
    println!("render (ms) {}", summary(render_t));
    println!("total  (ms) {}", summary(all_t));
    Ok(())
}
