//! fh2driver: the Rust build of FH2 Avatar Driver and its checks against avd (the Go reference).
//!
//!   fh2driver build [avatar=<dir>] [out=<dir>] [nofh3]   the package from an avatar export folder
//!   fh2driver build-from-manifest <pack> <manifest>      Encore's path: the export made in memory
//!   fh2driver export-compare <pack> <manifest> <dir>     that export against avdump driver's files
//!   fh2driver pkg-compare <ours> <avd's>                two packages file by file, textures decoded
//!   fh2driver verify [avatar=] [pkg=] [nofh3] [car...]   avd verify's skinning check
//!   fh2driver tex-quality <avatar> <ours> <avd's>        mip 0 of every texture against its source pixels
//!   fh2driver ctest <f|s|synthetic> <out>               avd ctest's rig and frames, for avatar-driver/tests/frame_test.c
//!   fh2driver install <azimuth> [pkg=] [dll=] | uninstall <azimuth>
//!   fh2driver gr2-compare [--all]          every .gr2 the build reads, expanded by granny (oodle1.rs) and by FH2's
//!                                          own decompressor under emulation (build/gr2unpack.exe, build/cache)

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use encore_fh2_driver::{Games, granny, zipr};
use sha1::{Digest, Sha1};

fn root() -> PathBuf {
    std::env::var_os("AVD_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"S:\Forza\Projects\FH2-AvatarDriver"))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(|s| s.as_str()) {
        Some("gr2-compare") => gr2_compare(&args[1..]),
        Some("swatch-info") => swatch_info(&args[1..]),
        Some("tex-compare") => tex_compare(&args[1..]),
        Some("alpha-error") => alpha_error(&args[1..]),
        Some("build") => build_cmd(&args[1..]),
        Some("pkg-compare") => pkg_compare(&args[1..]),
        Some("verify") => verify_cmd(&args[1..]),
        Some("install") => install_cmd(&args[1..]),
        Some("ctest") => ctest_cmd(&args[1..]),
        Some("tex-quality") => tex_quality(&args[1..]),
        Some("uninstall") => uninstall_cmd(&args[1..]),
        Some("export-compare") => export_compare(&args[1..]),
        Some("build-from-manifest") => build_from_manifest(&args[1..]),
        _ => Err("usage: fh2driver build [avatar=<dir>] [out=<dir>] [nofh3] | pkg-compare <ours> <avd's> | gr2-compare [--all] | swatch-info | tex-compare | alpha-error".into()),
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Every .gr2 member of the zips the build opens: the rigs' driver.gr2, each FH2 car's default set and each FH3
/// car's female set (`all`: every .gr2 of those folders; else idle and leftRightTurn, the ones the build expands).
fn gr2_sources(g: &Games, all: bool) -> Result<Vec<(PathBuf, String)>, String> {
    let mut out = vec![(g.fh2_drivers().join("stig.zip"), "driver.gr2".to_string())];
    if let Some(d) = g.fh3_drivers() {
        out.push((d.join("female.zip"), "driver.gr2".to_string()));
    }
    let mut dirs = vec![(g.fh2_cars(), "scene/drivers/default/")];
    if let Some(c) = g.fh3_cars() {
        dirs.push((c, "scene/drivers/female/"));
    }
    let fh2: Vec<String> = list_zips(&g.fh2_cars())?;
    for (dir, folder) in dirs {
        for car in &fh2 {
            let zp = dir.join(format!("{car}.zip"));
            let Ok(z) = zipr::Zip::open(&zp) else { continue };
            for n in z.names() {
                let l = n.replace('\\', "/").to_lowercase();
                if !l.starts_with(folder) || !l.ends_with(".gr2") {
                    continue;
                }
                let base = &l[folder.len()..];
                if all || base == "idle.gr2" || base == "leftrightturn.gr2" {
                    out.push((zp.clone(), n));
                }
            }
        }
    }
    Ok(out)
}

fn list_zips(dir: &Path) -> Result<Vec<String>, String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.to_lowercase().ends_with(".zip") && !n.starts_with('_'))
        .map(|n| n[..n.len() - 4].to_string())
        .collect();
    v.sort();
    Ok(v)
}

/// The emulated decompressor's output for `raw` (build/cache by content hash, else build/gr2unpack.exe).
fn reference_unpack(raw: &[u8]) -> Result<Vec<u8>, String> {
    let sum = Sha1::digest(raw);
    let hex: String = sum[..8].iter().map(|b| format!("{b:02x}")).collect();
    let dir = root().join("build").join("cache");
    let p = dir.join(format!("{hex}.gr2"));
    if let Ok(b) = std::fs::read(&p) {
        return Ok(b);
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    static SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let inp = dir.join(format!("in-{hex}-{}-{n}.gr2", std::process::id()));
    let tmp = dir.join(format!("in-{hex}-{}-{n}.gr2.out", std::process::id()));
    std::fs::write(&inp, raw).map_err(|e| e.to_string())?;
    let o = std::process::Command::new(root().join("build").join("gr2unpack.exe"))
        .arg(&inp)
        .arg(&tmp)
        .output()
        .map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&inp);
    if !o.status.success() {
        return Err(format!("gr2unpack: {}", String::from_utf8_lossy(&o.stderr)));
    }
    let b = std::fs::read(&tmp).map_err(|e| e.to_string())?;
    let _ = std::fs::rename(&tmp, &p);
    Ok(b)
}

fn gr2_compare(args: &[String]) -> Result<(), String> {
    let all = args.iter().any(|a| a == "--all");
    let g = Games::this_pc();
    let src = gr2_sources(&g, all)?;
    println!("{} .gr2 members", src.len());
    let next = AtomicUsize::new(0);
    let same = AtomicUsize::new(0);
    let plain = AtomicUsize::new(0);
    let bytes = AtomicUsize::new(0);
    let bad = Mutex::new(Vec::new());
    let t0 = std::time::Instant::now();
    let mine_time = Mutex::new(0f64);
    let formats = Mutex::new([0usize; 3]);
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some((zp, m)) = src.get(i) else { break };
                    let r = (|| -> Result<bool, String> {
                        let raw = zipr::read_member(zp, m)?;
                        {
                            let u = |o: usize| u32::from_le_bytes([raw[o], raw[o + 1], raw[o + 2], raw[o + 3]]) as usize;
                            let (t, n) = (0x20 + u(0x2c), u(0x30));
                            let mut f = formats.lock().unwrap();
                            for k in 0..n {
                                f[u(t + 44 * k).min(2)] += 1;
                            }
                        }
                        if !granny::file::is_packed(&raw) {
                            plain.fetch_add(1, Ordering::Relaxed);
                            return Ok(true);
                        }
                        let t = std::time::Instant::now();
                        let mine = granny::file::unpack(&raw)?;
                        *mine_time.lock().unwrap() += t.elapsed().as_secs_f64();
                        let want = reference_unpack(&raw)?;
                        bytes.fetch_add(want.len(), Ordering::Relaxed);
                        if mine != want {
                            let at = mine.iter().zip(&want).position(|(a, b)| a != b).unwrap_or(mine.len().min(want.len()));
                            return Err(format!("differs at byte {at} ({} vs {} bytes)", mine.len(), want.len()));
                        }
                        Ok(true)
                    })();
                    match r {
                        Ok(_) => {
                            same.fetch_add(1, Ordering::Relaxed);
                        }
                        Err(e) => bad.lock().unwrap().push(format!("{}::{m}: {e}", zp.display())),
                    }
                }
            });
        }
    });
    let bad = bad.into_inner().unwrap();
    for b in bad.iter().take(20) {
        println!("MISMATCH {b}");
    }
    println!(
        "{} of {} identical ({} stored uncompressed), {:.1} MB expanded; {} differ; {:.1} s ({:.1} s decompressing, all threads); sections by format 0/1/2: {:?}",
        same.load(Ordering::Relaxed),
        src.len(),
        plain.load(Ordering::Relaxed),
        bytes.load(Ordering::Relaxed) as f64 / 1e6,
        bad.len(),
        t0.elapsed().as_secs_f64(),
        mine_time.into_inner().unwrap(),
        formats.into_inner().unwrap()
    );
    if bad.is_empty() {
        Ok(())
    } else {
        Err(format!("{} files differ", bad.len()))
    }
}

/// swatch-info <zip> [prefix]: the TXCH header of every swatchbin in a zip (name prefix, case aside).
fn swatch_info(args: &[String]) -> Result<(), String> {
    let zp = args.first().ok_or("swatch-info <zip> [prefix]")?;
    let pre = args.get(1).map(|s| s.to_lowercase()).unwrap_or_default();
    let mut z = zipr::Zip::open(zp)?;
    for (i, n) in z.names().into_iter().enumerate() {
        let l = n.to_lowercase();
        if !l.ends_with(".swatchbin") || !l.starts_with(&pre) {
            continue;
        }
        let raw = z.read_index(i)?;
        let h = encore_fh2_driver::swatch::header(&raw)?;
        let bn = encore_fh2_driver::grub::Bundle::parse(&raw)?;
        let data = bn.first("TXCB").map(|b| b.data.len()).unwrap_or(0);
        println!(
            "{n}: {}x{} mips {} fmt {} tile {} srgb {} flags {:#010x} unk {} depth {} data {} bytes",
            h.w,
            h.h,
            h.mips,
            h.fmt(),
            h.tile_mode(),
            h.srgb(),
            h.flags,
            h.unk,
            h.depth,
            data
        );
    }
    Ok(())
}

/// tex-compare <zip> <member prefix> <png> [alpha]: one of avd's textures (texconv's mips and GPU BC7, tiled by
/// xg.dll) against this crate's from the same source pixels: PSNR of each against the source per mip, and the time.
fn tex_compare(args: &[String]) -> Result<(), String> {
    use encore_fh2_driver::{img, swatch, texture};
    let (zp, pre, png) = (
        args.first().ok_or("tex-compare <zip> <prefix> <png> [alpha]")?,
        args.get(1).ok_or("prefix")?.to_lowercase(),
        args.get(2).ok_or("png")?,
    );
    let alpha: Option<u8> = args.get(3).and_then(|a| a.parse().ok());
    let mut src = img::load_png(Path::new(png))?;
    if let Some(a) = alpha {
        for i in (3..src.px.len()).step_by(4) {
            src.px[i] = a;
        }
    }
    let mut z = zipr::Zip::open(zp)?;
    let names = z.names();
    let i = names.iter().position(|n| n.to_lowercase().starts_with(&pre)).ok_or("no such member")?;
    let (h, avd) = swatch::read(&z.read_index(i)?)?;
    println!("{}: {}x{} fmt {} mips {}", names[i], h.w, h.h, h.fmt(), h.mips);
    let srgb = swatch::is_srgb(avd.fmt);
    let t = std::time::Instant::now();
    let mine = texture::from_rgba(&src.px, src.w, src.h, avd.fmt)?;
    let el = t.elapsed().as_secs_f64();
    let lin = texture::mip_chain(&src.px, src.w, src.h, srgb);
    let gam = texture::mip_chain(&src.px, src.w, src.h, false);
    let rgb = [true, true, true, false];
    for m in 0..avd.mips.len() {
        let a = texture::decode(&avd, m)?;
        let b = texture::decode(&mine, m)?;
        println!(
            "  mip {m:2}: avd vs linear-light mips {:6.2} dB, vs plain mips {:6.2} dB | ours vs linear-light mips {:6.2} dB | ours vs avd {:6.2} dB | alpha avd {:6.2} ours {:6.2}",
            texture::psnr(&a, &lin[m].0, rgb),
            texture::psnr(&a, &gam[m].0, rgb),
            texture::psnr(&b, &lin[m].0, rgb),
            texture::psnr(&a, &b, rgb),
            texture::psnr(&a, &lin[m].0, [false, false, false, true]),
            texture::psnr(&b, &lin[m].0, [false, false, false, true]),
        );
    }
    println!("  encoded in {el:.2} s");
    Ok(())
}

/// alpha-error <zip> <prefix> <png> <alpha>: the largest and mean alpha error of avd's texture and ours.
fn alpha_error(args: &[String]) -> Result<(), String> {
    use encore_fh2_driver::{img, swatch, texture};
    let (zp, pre, png) = (&args[0], args[1].to_lowercase(), &args[2]);
    let a: u8 = args[3].parse().map_err(|_| "alpha")?;
    let mut src = img::load_png(Path::new(png))?;
    for i in (3..src.px.len()).step_by(4) {
        src.px[i] = a;
    }
    let mut z = zipr::Zip::open(zp)?;
    let names = z.names();
    let i = names.iter().position(|n| n.to_lowercase().starts_with(&pre)).ok_or("no such member")?;
    let (_, avd) = swatch::read(&z.read_index(i)?)?;
    let t = std::time::Instant::now();
    let mine = texture::from_rgba(&src.px, src.w, src.h, avd.fmt)?;
    println!("encoded in {:.2} s", t.elapsed().as_secs_f64());
    for (name, tex) in [("avd", &avd), ("ours", &mine)] {
        let d = texture::decode(tex, 0)?;
        let errs: Vec<i32> = d.iter().skip(3).step_by(4).map(|&x| (x as i32 - a as i32).abs()).collect();
        let max = errs.iter().max().copied().unwrap_or(0);
        let mean = errs.iter().sum::<i32>() as f64 / errs.len() as f64;
        let exact = errs.iter().filter(|&&e| e == 0).count() as f64 / errs.len() as f64;
        println!(
            "  {name}: alpha off by at most {max}, mean {mean:.3}, exact in {:.1}% of texels; RGB {:.2} dB",
            exact * 100.0,
            texture::psnr(&d, &src.px, [true, true, true, false])
        );
    }
    Ok(())
}

fn kv<'a>(args: &'a [String], key: &str) -> Option<&'a str> {
    args.iter().find_map(|a| a.strip_prefix(&format!("{key}=")))
}

/// build [avatar=<dir>] [out=<dir>] [nofh3]: the package from an avatar export folder (avatar.json and partNN.png).
fn build_cmd(args: &[String]) -> Result<(), String> {
    use encore_fh2_driver::{avatar::Avatar, package};
    let dir = PathBuf::from(kv(args, "avatar").unwrap_or(r"S:\Forza\Projects\FH2-AvatarDriver\build\avatar\preset00"));
    let out = PathBuf::from(kv(args, "out").unwrap_or(r"S:\DevCache\tmp\rust-build\Avatar Driver"));
    let mut g = Games::this_pc();
    if args.iter().any(|a| a == "nofh3") {
        g.fh3 = None;
    }
    let t0 = std::time::Instant::now();
    let av = Avatar::load_dir(&dir)?;
    let t_load = t0.elapsed().as_secs_f64();
    let last = Mutex::new((String::new(), std::time::Instant::now()));
    let stages = Mutex::new(Vec::<(String, f64)>::new());
    let progress = |stage: &str, done: usize, total: usize| {
        let mut l = last.lock().unwrap();
        if l.0 != stage {
            if !l.0.is_empty() {
                stages.lock().unwrap().push((l.0.clone(), l.1.elapsed().as_secs_f64()));
            }
            *l = (stage.to_string(), std::time::Instant::now());
        }
        if done == total {
            eprintln!("  {stage}: {done}/{total}");
        }
    };
    let source = dir.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let built = package::build(&g, av, &source, &progress)?;
    {
        let l = last.lock().unwrap();
        stages.lock().unwrap().push((l.0.clone(), l.1.elapsed().as_secs_f64()));
    }
    let t_build = t0.elapsed().as_secs_f64();
    package::write_dir(&built, &out)?;
    println!("package: {} ({})", out.display(), package::summary(&built));
    println!(
        "read {:.0} MB of zip members (as stored), {} cores",
        zipr::READ.load(Ordering::Relaxed) as f64 / 1e6,
        std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0)
    );
    println!(
        "time: {:.1} s in all ({:.2} s reading the avatar, {:.1} s building, {:.1} s writing)",
        t0.elapsed().as_secs_f64(),
        t_load,
        t_build - t_load,
        t0.elapsed().as_secs_f64() - t_build
    );
    for (s, t) in stages.into_inner().unwrap() {
        println!("  {s}: {t:.1} s");
    }
    Ok(())
}

/// pkg-compare <ours> <avd's>: two built packages file by file; zips entry by entry, textures decoded.
fn pkg_compare(args: &[String]) -> Result<(), String> {
    use encore_fh2_driver::{swatch, texture};
    let (a, b) = (
        Path::new(args.first().ok_or("pkg-compare <ours> <avd's>")?),
        Path::new(args.get(1).ok_or("pkg-compare <ours> <avd's>")?),
    );
    let mut bad = 0;
    for f in ["mod.json", "database.json", "AvatarDriver.cars", "AvatarDriver.rig"] {
        let (x, y) = (
            std::fs::read(a.join(f)).map_err(|e| format!("{f}: {e}"))?,
            std::fs::read(b.join(f)).map_err(|e| format!("{f}: {e}"))?,
        );
        if x == y {
            println!("{f}: byte-identical ({} bytes)", x.len());
        } else {
            bad += 1;
            let at = x.iter().zip(&y).position(|(p, q)| p != q).unwrap_or(x.len().min(y.len()));
            let line = y[..at].iter().filter(|&&c| c == b'\n').count() + 1;
            println!("{f}: DIFFERS at byte {at} (line {line}), {} vs {} bytes", x.len(), y.len());
        }
    }
    let drv = |p: &Path| p.join("media").join("drivers");
    let mut zips: Vec<String> = std::fs::read_dir(drv(b))
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    zips.sort();
    for zn in zips {
        let (za, zb) = (drv(a).join(&zn), drv(b).join(&zn));
        let (ra, rb) = (
            std::fs::read(&za).map_err(|e| format!("{zn}: {e}"))?,
            std::fs::read(&zb).map_err(|e| format!("{zn}: {e}"))?,
        );
        if ra == rb {
            println!("{zn}: byte-identical ({} bytes)", ra.len());
            continue;
        }
        let (mut x, mut y) = (zipr::Zip::open(&za)?, zipr::Zip::open(&zb)?);
        let (nx, ny) = (x.names(), y.names());
        if nx != ny {
            bad += 1;
            println!("{zn}: DIFFERENT ENTRIES ({} vs {})", nx.len(), ny.len());
            continue;
        }
        let (mut same, mut tex, mut other) = (0, 0, 0);
        let mut worst_rgb = f64::INFINITY;
        let mut worst_a = f64::INFINITY;
        for (i, n) in nx.iter().enumerate() {
            let (dx, dy) = (x.read_index(i)?, y.read_index(i)?);
            if dx == dy {
                same += 1;
                continue;
            }
            if n.ends_with(".swatchbin") {
                let ((hx, tx), (hy, ty)) = (swatch::read(&dx)?, swatch::read(&dy)?);
                if hx != hy {
                    bad += 1;
                    println!("  {n}: TXCH headers differ");
                    continue;
                }
                tex += 1;
                let mut line = format!("  {n}: {}x{} fmt {}:", hx.w, hx.h, hx.fmt());
                for m in 0..tx.mips.len() {
                    let (px, py) = (texture::decode(&tx, m)?, texture::decode(&ty, m)?);
                    let rgb = texture::psnr(&px, &py, [true, true, true, false]);
                    let al = texture::psnr(&px, &py, [false, false, false, true]);
                    if m == 0 {
                        worst_rgb = worst_rgb.min(rgb);
                        worst_a = worst_a.min(al);
                        line += &format!(" mip0 ours vs avd's RGB {rgb:.1} dB, alpha {al:.1} dB");
                    }
                }
                println!("{line}");
            } else {
                other += 1;
                let at = dx.iter().zip(&dy).position(|(p, q)| p != q).unwrap_or(dx.len().min(dy.len()));
                println!("  {n}: DIFFERS at byte {at} ({} vs {} bytes)", dx.len(), dy.len());
            }
        }
        bad += other;
        println!(
            "{zn}: {} entries, {same} byte-identical, {tex} textures within the encoders (worst mip 0: RGB {worst_rgb:.1} dB, alpha {worst_a:.1} dB), {other} other entries differ",
            nx.len()
        );
    }
    if bad == 0 { Ok(()) } else { Err(format!("{bad} differences")) }
}

/// verify [avatar=<dir>] [pkg=<dir>] [car...]: the skinning check of a built package (avd verify without renders).
fn verify_cmd(args: &[String]) -> Result<(), String> {
    use encore_fh2_driver::{avatar::Avatar, verify};
    let dir = PathBuf::from(kv(args, "avatar").unwrap_or(r"S:\Forza\Projects\FH2-AvatarDriver\build\avatar\preset00"));
    let pkg = PathBuf::from(kv(args, "pkg").unwrap_or(r"S:\DevCache\tmp\rust-build\Avatar Driver"));
    let mut g = Games::this_pc();
    if args.iter().any(|a| a == "nofh3") {
        g.fh3 = None;
    }
    let only: Vec<&str> = args.iter().filter(|a| !a.contains('=') && *a != "nofh3").map(|s| s.as_str()).collect();
    let cars: Vec<&str> = if only.is_empty() { verify::CARS.to_vec() } else { only };
    let t = std::time::Instant::now();
    let rep = verify::verify(&g, Avatar::load_dir(&dir)?, &pkg, &cars)?;
    for l in &rep.lines {
        println!("{l}");
    }
    println!(
        "worst vertex {:.5} m, worst inverse bind {:.2e}, {:.1} s",
        rep.worst,
        rep.worst_bind,
        t.elapsed().as_secs_f64()
    );
    if rep.worst > 0.0005 {
        Err("built model off the export by more than 0.5 mm".into())
    } else {
        Ok(())
    }
}

fn open_pack(dir: &Path) -> Result<(encore_avatar::toc::Toc<'static>, Vec<encore_avatar::skeleton::Bone>), String> {
    use encore_avatar::pack::{self, Files};
    let f = pack::Folder::open(dir)?;
    let t = encore_avatar::toc::Toc::open_owned(pack::need(&f as &dyn Files, pack::TOC)?)?;
    let bones = encore_avatar::skeleton::parse(&pack::need(&f as &dyn Files, pack::SKELETON)?)?;
    Ok((t, bones))
}

/// export-compare <avatar pack> <manifest> <avdump driver's folder>: the in-memory export of a manifest against the
/// avatar.json and partNN.png avdump driver wrote for it.
fn export_compare(args: &[String]) -> Result<(), String> {
    use encore_fh2_driver::{export, img};
    let (pack, man, dir) = (Path::new(&args[0]), Path::new(&args[1]), Path::new(&args[2]));
    let (t, bones) = open_pack(pack)?;
    let m = std::fs::read(man).map_err(|e| format!("{}: {e}", man.display()))?;
    let tm = std::time::Instant::now();
    let ex = export::export(&m, &t, &bones, &encore_avatar::avatar::Look::default(), export::TEX)?;
    let el = tm.elapsed().as_secs_f64();
    let want = std::fs::read_to_string(dir.join("avatar.json")).map_err(|e| e.to_string())?;
    let mut bad = 0;
    if ex.json == want {
        println!("avatar.json: byte-identical ({} bytes)", want.len());
    } else {
        bad += 1;
        let at = ex.json.bytes().zip(want.bytes()).position(|(a, b)| a != b).unwrap_or(0);
        println!(
            "avatar.json: DIFFERS at byte {at} ({} vs {} bytes): ours {:?} / avdump {:?}",
            ex.json.len(),
            want.len(),
            &ex.json[at.saturating_sub(40)..(at + 40).min(ex.json.len())],
            &want[at.saturating_sub(40)..(at + 40).min(want.len())]
        );
    }
    for (name, px) in &ex.textures {
        let theirs = img::load_png(&dir.join(name))?;
        let png_same = encore_avatar::png::rgba(px.w, px.h, &px.px) == std::fs::read(dir.join(name)).map_err(|e| e.to_string())?;
        if theirs == *px {
            println!(
                "{name}: {}x{} pixels identical{}",
                px.w,
                px.h,
                if png_same { ", PNG file byte-identical" } else { "" }
            );
        } else {
            bad += 1;
            println!("{name}: PIXELS DIFFER");
        }
    }
    println!("export in {el:.2} s");
    if bad == 0 { Ok(()) } else { Err(format!("{bad} differences")) }
}

/// build-from-manifest <avatar pack> <manifest> [out=<dir>] [nofh3]: Encore's path, the export made in memory and
/// built straight from it.
fn build_from_manifest(args: &[String]) -> Result<(), String> {
    use encore_fh2_driver::{export, package};
    let (pack, man) = (Path::new(&args[0]), Path::new(&args[1]));
    let out = PathBuf::from(kv(args, "out").unwrap_or(r"S:\DevCache\tmp\rust-build\from-manifest"));
    let mut g = Games::this_pc();
    if args.iter().any(|a| a == "nofh3") {
        g.fh3 = None;
    }
    let t0 = std::time::Instant::now();
    let (t, bones) = open_pack(pack)?;
    let t_pack = t0.elapsed().as_secs_f64();
    let m = std::fs::read(man).map_err(|e| format!("{}: {e}", man.display()))?;
    let ex = export::export(&m, &t, &bones, &encore_avatar::avatar::Look::default(), export::TEX)?;
    let av = ex.avatar()?;
    let t_ex = t0.elapsed().as_secs_f64();
    let stem = man.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let built = package::build(&g, av, &stem, &|_, _, _| {})?;
    let t_b = t0.elapsed().as_secs_f64();
    package::write_dir(&built, &out)?;
    println!("package: {} ({})", out.display(), package::summary(&built));
    println!(
        "time: pack {t_pack:.2} s, export {:.2} s, build {:.1} s, write {:.1} s",
        t_ex - t_pack,
        t_b - t_ex,
        t0.elapsed().as_secs_f64() - t_b
    );
    Ok(())
}

/// install <azimuth> [pkg=<built dir>] [dll=<AvatarDriver.dll>]
fn install_cmd(args: &[String]) -> Result<(), String> {
    use encore_fh2_driver::{install, package};
    let az = PathBuf::from(args.first().ok_or("install <azimuth folder> [pkg=<dir>] [dll=<path>]")?);
    let pkg = PathBuf::from(kv(args, "pkg").unwrap_or(r"S:\DevCache\tmp\rust-build\Avatar Driver"));
    let dll = PathBuf::from(kv(args, "dll").unwrap_or(r"S:\Forza\Projects\FH2-AvatarDriver\mod\build\AvatarDriver.dll"));
    let b = package::Built::from_dir(&pkg)?;
    let dll = std::fs::read(&dll).map_err(|e| format!("{}: {e}", dll.display()))?;
    let r = install::install(&az, &b, &dll, true)?;
    println!(
        "installed {} (DriverModels Id {}); load order: {}",
        r.dest.display(),
        r.id,
        r.order.join(", ")
    );
    println!("Player Character: {:?}", install::selected(&az)?);
    Ok(())
}

fn uninstall_cmd(args: &[String]) -> Result<(), String> {
    use encore_fh2_driver::install;
    let az = PathBuf::from(args.first().ok_or("uninstall <azimuth folder>")?);
    install::uninstall(&az)?;
    println!("removed; Player Character: {:?}", install::selected(&az)?);
    Ok(())
}

/// ctest <f|s> <out dir>: avd ctest's rig file and sampled frames (Granny world in, RigBuild::frame's world out) for
/// avatar-driver/tests/frame_test.c, from preset 00 (`avatar=<avdump driver folder>` for another avatar).
/// ctest synthetic <out dir>: the same files for synth.rs's made-up avatar, rig and poses (no game file; what CI runs).
fn ctest_cmd(args: &[String]) -> Result<(), String> {
    use encore_fh2_driver::{
        avatar::Avatar,
        cars::anim_of,
        math::V3,
        rig::{RigBuild, RigSrc},
        synth,
    };
    let kind = args.first().ok_or("ctest <f|s|synthetic> <out dir>")?.as_str();
    let dir = PathBuf::from(args.get(1).ok_or("ctest <f|s|synthetic> <out dir>")?);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let write = |rb: &RigBuild, frames: &[(Vec<encore_fh2_driver::math::M4>, V3, f64)]| -> Result<(), String> {
        let mut rig = String::new();
        rb.write_rig(&mut rig);
        std::fs::write(dir.join(format!("{kind}.rig")), rig).map_err(|e| e.to_string())?;
        println!("{kind}: {} frames, {} bones", frames.len(), rb.gr.names.len());
        std::fs::write(dir.join(format!("{kind}.frames")), rb.frame_test_vectors(frames)).map_err(|e| e.to_string())
    };
    if kind == "synthetic" {
        let av = synth::avatar();
        let rb = synth::rig(&av);
        return write(&rb, &synth::frames(&rb, 64));
    }
    let g = Games::this_pc();
    let dm = zipr::read_member(g.fh2_drivers().join("default.zip"), "driver.modelbin")?;
    let from = kv(args, "avatar")
        .map(PathBuf::from)
        .unwrap_or_else(|| root().join("build").join("avatar").join("preset00"));
    let av = Avatar::load_dir(&from)?.for_package(&dm)?;
    let rb = RigBuild::new(&av, RigSrc::of(kind, &g)?)?;
    let (set, dirz) = if rb.src.fh3 {
        ("female", g.fh3_cars().ok_or("no FH3")?)
    } else {
        ("default", g.fh2_cars())
    };
    let mut frames = Vec::new();
    for car in ["ACU_IntegraR_01", "LAM_Huracan_15", "FER_LaFerrari_13"] {
        for an in ["idle", "leftRightTurn", "shiftUp", "321DriverCin"] {
            let a = match zipr::read_member(dirz.join(format!("{car}.zip")), &format!("scene/Drivers/{set}/{an}.gr2")).and_then(|r| anim_of(&r)) {
                Ok(a) => a,
                Err(e) => {
                    println!("skip {car} {an} {e}");
                    continue;
                }
            };
            for k in 0..=4 {
                let t = a.duration * k as f64 / 4.0;
                frames.push((
                    rb.gr.world(Some(&a), t),
                    V3::new(0.0, -0.01 * k as f64, 0.01 * (k + 1) as f64),
                    1.0 + 0.07 * k as f64,
                ));
            }
        }
    }
    write(&rb, &frames)
}

/// tex-quality <avatar dir> <our package> <avd's package>: mip 0 of every texture against the exact pixels it was
/// encoded from, ours (block_compression) and avd's (texconv's GPU BC7).
fn tex_quality(args: &[String]) -> Result<(), String> {
    use encore_fh2_driver::{avatar::Avatar, package, swatch, texture};
    let (dir, ours, theirs) = (Path::new(&args[0]), Path::new(&args[1]), Path::new(&args[2]));
    let srcs = package::texture_sources(&Games::this_pc(), Avatar::load_dir(dir)?)?;
    let zp = |p: &Path| p.join("media").join("drivers").join("Avatar.zip");
    let (mut zo, mut zt) = (zipr::Zip::open(zp(ours))?, zipr::Zip::open(zp(theirs))?);
    println!(
        "{:<40} {:>9} {:>9} {:>9} {:>9} {:>6} {:>6}",
        "texture", "RGB ours", "RGB avd", "A ours", "A avd", "dA us", "dA avd"
    );
    for (member, rgba, _w, _h, _fmt) in &srcs {
        let (_, to) = swatch::read(&zo.read(member)?)?;
        let (_, tt) = swatch::read(&zt.read(member)?)?;
        let (o, t) = (texture::decode(&to, 0)?, texture::decode(&tt, 0)?);
        let maxa = |d: &[u8]| {
            d.iter()
                .zip(rgba.iter())
                .skip(3)
                .step_by(4)
                .map(|(a, b)| (*a as i32 - *b as i32).abs())
                .max()
                .unwrap_or(0)
        };
        let short = member
            .trim_start_matches("Textures/")
            .split("_diff_")
            .next()
            .unwrap_or(member)
            .split('-')
            .next()
            .unwrap_or("")
            .to_string();
        println!(
            "{:<40} {:>8.2}  {:>8.2}  {:>8.2}  {:>8.2}  {:>5} {:>6}",
            short.chars().take(40).collect::<String>(),
            texture::psnr(&o, rgba, [true, true, true, false]),
            texture::psnr(&t, rgba, [true, true, true, false]),
            texture::psnr(&o, rgba, [false, false, false, true]),
            texture::psnr(&t, rgba, [false, false, false, true]),
            maxa(&o),
            maxa(&t)
        );
    }
    Ok(())
}
