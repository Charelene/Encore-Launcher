//! `cargo run -p encore-avatar --example dashview -- --pack <avatar pack> --avatar <avatar.bin> <out dir>`
//!
//! Renders a saved avatar through the two cameras the Xbox 360 dashboard's XuiAvatar control uses (dash.xex 17559, FUN_9276d698):
//! the custom view of the Me and friend slots (eye (-1.435, 0.89, 3.4645), focus (0, 0.89, 0), 45 degrees) and the default view
//! (every other dash avatar). Pictures are RGBA over transparency, square, the control's box times `--scale` (2 unless given).
use std::path::PathBuf;
use std::sync::Arc;

use encore_avatar::editor::data::{Data, Paths};
use encore_avatar::editor::{edit, work};
use encore_avatar::pack::{Files, Folder};
use encore_avatar::{avatar, png, shade};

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
    let mut look = avatar::Look::default();
    let m = match preset {
        Some(n) => data.presets.get(n).cloned().ok_or_else(|| format!("no preset {n}"))?,
        None => {
            let colours = PathBuf::from(format!("{}.colours", avatar_file.display()));
            if let Ok(s) = std::fs::read_to_string(&colours) {
                for l in s.lines() {
                    let mut it = l.split_whitespace().filter_map(|v| v.parse::<usize>().ok());
                    if let (Some(a), Some(b)) = (it.next(), it.next()) {
                        look.palettes.insert(a, b);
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
    let built = work::build(&data, &mut cache, 0, &m, &look);
    let idle = data.clips.get("idle_n_look_up").map(|c| Arc::new(c.pose(0.0)));
    let sz = work::Size::new(size.0, size.1, female);
    let parts = work::pose_parts(&data, &built.parts, idle.as_deref(), &sz);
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
    Ok(())
}
