//! avdump: the Xbox 360 Avatar Editor's files, read from a dump on this PC (nothing from a console is in this repository).
//!
//!   avdump stfs <package> [<out-dir>]   list an STFS package (CON/LIVE/PIRS), or extract every file into <out-dir>
//!   avdump imports <xex> <image> <tables-dir>
//!                                       every import record (address, type, lib, ordinal, name) and every export
//!                                       (address, 2, self, ordinal, name) as TSV; names from Xenia's *_table.inc

use encore_avatar::{anim, avatar, bake, manifest, mesh, patch, png, shade, skeleton, stfs, strb, texture, toc, xenos, xex};

/// Every texture of each STRB file, one PNG per slice: <stem>_b<block>_t<index>_s<slice>.png (RGBA).
fn tex_cmd(args: &[String]) -> Result<(), String> {
    let (out, files) = args.split_last().ok_or("tex needs files and an output folder")?;
    let out = Path::new(out);
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    for f in files {
        let d = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?;
        let stem = Path::new(f).file_stem().and_then(|s| s.to_str()).unwrap_or("x").to_string();
        for (bi, kind, k, t) in texture::of_asset(&d).map_err(|e| format!("{f}: {e}"))? {
            println!(
                "{stem}\tblock {bi} (type {kind})\ttex {k}\t{:08x}\t{}x{}\tslices {}\tempty {}\tlinear {}",
                t.format, t.width, t.height, t.slices, t.empty, t.linear
            );
            if t.empty {
                continue;
            }
            for s in 0..t.slices as usize {
                let rgba = t.decode(s)?;
                let n = (rgba.len() / 4).max(1) as u64;
                let avg: Vec<u64> = (0..4)
                    .map(|c| rgba.iter().skip(c).step_by(4).map(|&v| v as u64).sum::<u64>() / n)
                    .collect();
                if s == 0 {
                    println!("\t\tslice 0 average rgba {:?}", avg);
                }
                let name = out.join(format!("{stem}_b{bi}_t{k}_s{s}.png"));
                std::fs::write(&name, png::rgba(t.width as usize, t.height as usize, &rgba)).map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(())
}

/// Every mesh block (type 3) of one STRB file: header, sub-meshes, vertex elements; with <out.obj>, the geometry.
fn mesh_cmd(p: &Path, out: Option<&Path>) -> Result<(), String> {
    let d = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
    let s = strb::Strb::open(&d)?;
    let mut objs = String::new();
    for (bi, b) in s.blocks()?.iter().enumerate() {
        if b.kind != 3 {
            continue;
        }
        let raw = strb::unpack(&d[b.data..b.data + b.len as usize])?;
        let m = mesh::parse(&raw)?;
        println!("block {bi}: {} bytes unpacked, header {:x?}", raw.len(), m.header);
        for (i, sm) in m.subs.iter().enumerate() {
            println!(
                "  sub {i}: id {:08x} tris {} verts {} type {} stride {} (?) {} voff 0x{:x} ioff 0x{:x}",
                sm.id, sm.triangles, sm.vertices, sm.vtype, sm.stride, sm.unknown, sm.voff, sm.ioff
            );
            for e in &sm.elements {
                println!("    element {}", e.iter().map(|x| format!("{x:02x}")).collect::<String>());
            }
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for p in &sm.pos {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            let maxi = sm.idx.iter().max().copied().unwrap_or(0);
            println!("    bounds {lo:?} .. {hi:?}, max index {maxi}");
            for k in 0..sm.pos.len().min(3) {
                println!("    v{k} {:?} fields {:08x?} raw16 {:04x?}", sm.pos[k], sm.fields[k], sm.raw16[k]);
            }
        }
        println!("  texture records start at 0x{:x} of 0x{:x}", m.textures_at, raw.len());
        let mut at = m.textures_at;
        for k in 0..m.header[6] {
            match texture::read(&raw, at, true) {
                Ok((t, next)) => {
                    println!(
                        "  tex {k}: off 0x{:x} size 0x{:x} fmt {:08x} {}x{} size 0x{:x} slice 0x{:x} x{} empty {} linear {} row {} x {} -> data {} bytes",
                        t.offset, t.size_prefix, t.format, t.width, t.height, t.size, t.slice_size, t.slices, t.empty, t.linear, t.row_bytes, t.rows, t.data.len()
                    );
                    at = next;
                }
                Err(e) => {
                    println!("  tex {k}: {e}");
                    break;
                }
            }
        }
        println!("  after textures: 0x{at:x} of 0x{:x}", raw.len());
        objs.push_str(&mesh::obj(&m));
    }
    if let Some(o) = out {
        std::fs::write(o, objs).map_err(|e| format!("{}: {e}", o.display()))?;
    }
    Ok(())
}

/// One line per block of each file: file, block index, offset, type, length, count, first data bytes, and
/// whether the block is an LZX chunk stream (with --unpack <dir>, its unpacked bytes are written there).
fn strb_cmd(args: &[String]) -> Result<(), String> {
    let unpack_dir = args.iter().position(|a| a == "--unpack").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    let files: Vec<&String> = args
        .iter()
        .enumerate()
        .filter(|(i, a)| *a != "--unpack" && (*i == 0 || args[i - 1] != "--unpack"))
        .map(|(_, a)| a)
        .collect();
    for f in files {
        let d = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?;
        let s = match strb::Strb::open(&d) {
            Ok(s) => s,
            Err(e) => {
                println!("{f}\tERROR\t{e}");
                continue;
            }
        };
        let fmt = if s.format == strb::AVATAR_FORMAT {
            format!("avatar/v{}", s.version)
        } else {
            toc::guid(&s.format)
        };
        match s.blocks() {
            Ok(bs) => {
                for (i, b) in bs.iter().enumerate() {
                    let n = (b.len as usize).min(16);
                    let body = &d[b.data..b.data + b.len as usize];
                    let head: String = body[..n].iter().map(|x| format!("{x:02x}")).collect();
                    let packing = match strb::chunks(body) {
                        Some(cs) => {
                            let total: usize = cs.iter().map(|c| c.3).sum();
                            match strb::unpack(body) {
                                Ok(u) => {
                                    if let Some(dir) = &unpack_dir {
                                        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                                        let stem = Path::new(f).file_stem().and_then(|s| s.to_str()).unwrap_or("x");
                                        std::fs::write(dir.join(format!("{stem}.b{i}.t{}.bin", b.kind)), &u).map_err(|e| e.to_string())?;
                                    }
                                    format!("lzx {} chunks -> {} (ok {})", cs.len(), total, u.len())
                                }
                                Err(e) => format!("lzx {} chunks -> {} FAILED {e}", cs.len(), total),
                            }
                        }
                        None => "raw".into(),
                    };
                    println!("{f}\t{i}\t0x{:x}\t{}\t{}\t{}\t{fmt}\t{head}\t{packing}", b.off, b.kind, b.len, b.count);
                }
            }
            Err(e) => println!("{f}\tERROR\t{e}"),
        }
    }
    Ok(())
}

fn manifest_cmd(files: &[String]) -> Result<(), String> {
    let toc_path = files.iter().position(|a| a == "--toc").and_then(|i| files.get(i + 1));
    let toc_data = match toc_path {
        Some(p) => Some(std::fs::read(p).map_err(|e| format!("{p}: {e}"))?),
        None => None,
    };
    let toc = match &toc_data {
        Some(d) => Some(toc::Toc::open(d)?),
        None => None,
    };
    let mut skip = false;
    for f in files {
        if skip {
            skip = false;
            continue;
        }
        if f == "--toc" {
            skip = true;
            continue;
        }
        let m = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?;
        println!("== {f}");
        manifest::print(&m, toc.as_ref())?;
    }
    Ok(())
}

fn toc_cmd(p: &Path, out: Option<&Path>) -> Result<(), String> {
    let d = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
    let t = toc::Toc::open(&d)?;
    println!(
        "# version {}, {} records, {} name slots, pack {}",
        t.version,
        t.count,
        t.slots,
        toc::guid(&d[0..16])
    );
    println!("# idx\tflags\ttag\tid\tw98\tblob_off\tblob_size\tmagic\textra\tname0\tname1");
    for i in 0..t.count {
        let r = t.rec(i);
        let (bo, bs) = r.blob();
        let magic = d
            .get(bo as usize..bo as usize + 4)
            .map(|m| String::from_utf8_lossy(m).into_owned())
            .unwrap_or_default();
        // Any non-zero word in the unnamed middle part, as +off=value.
        let mut extra = Vec::new();
        for o in (0x08..0x98).step_by(4).chain((0xac..0xbc).step_by(4)) {
            let w = r.u32(o);
            if w != 0 {
                extra.push(format!("+{o:02x}={w:08x}"));
            }
        }
        let t4 = r.tag();
        println!(
            "{i}\t{:08x}\t{:02x}{:02x}{:02x}{:02x}\t{}\t{:08x}\t{bo:08x}\t{bs}\t{magic}\t{}\t{}\t{}",
            r.flags(),
            t4[0],
            t4[1],
            t4[2],
            t4[3],
            r.id(),
            r.u32(0x98),
            extra.join(" "),
            t.string(r.name_off(0)),
            t.string(r.name_off(1))
        );
        if let Some(o) = out {
            std::fs::create_dir_all(o).map_err(|e| format!("{}: {e}", o.display()))?;
            let blob = d
                .get(bo as usize..(bo + bs) as usize)
                .ok_or_else(|| format!("record {i}: blob past the end"))?;
            std::fs::write(o.join(format!("{i:04}_{}.strb", r.id())), blob).map_err(|e| format!("{e}"))?;
        }
    }
    Ok(())
}

fn imports_cmd(xp: &Path, ip: &Path, tables: &Path) -> Result<(), String> {
    let x = std::fs::read(xp).map_err(|e| format!("{}: {e}", xp.display()))?;
    let img = std::fs::read(ip).map_err(|e| format!("{}: {e}", ip.display()))?;
    let base = xex::header_value(&x, 0x0001_0201)?.ok_or("no image base in the header")?;
    let names = xex::load_names(tables);
    for (a, ty, lib, ord, nm) in xex::imports(&x, &img, base, &names)? {
        println!("0x{a:08x}\t{ty}\t{lib}\t{ord}\t{nm}");
    }
    let me = xp.file_name().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    let me = if me.contains("xam") {
        "xam"
    } else if me.contains("xboxkrnl") {
        "xboxkrnl"
    } else {
        ""
    };
    for (a, ord) in xex::exports(&x, &img, base)? {
        let nm = names.get(&(me.to_string(), ord)).cloned().unwrap_or_else(|| format!("export_{ord}"));
        println!("0x{a:08x}\t2\tself\t{ord}\t{nm}");
    }
    Ok(())
}

use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn stfs_cmd(pkg: &Path, out: Option<&Path>) -> Result<(), String> {
    let d = std::fs::read(pkg).map_err(|e| format!("{}: {e}", pkg.display()))?;
    let p = stfs::Package::open(&d)?;
    println!(
        "{}: \"{}\" title {:08X} content type {:08X}, {} entries",
        pkg.display(),
        p.display_name,
        p.title_id,
        p.content_type,
        p.entries.len()
    );
    for (i, e) in p.entries.iter().enumerate() {
        let path = p.path(i);
        if e.dir {
            println!("{:>10}  {path}/", "");
            if let Some(o) = out {
                std::fs::create_dir_all(o.join(&path)).map_err(|e| format!("{path}: {e}"))?;
            }
            continue;
        }
        println!("{:>10}  {path}", e.size);
        if let Some(o) = out {
            let data = p.read(e).map_err(|err| format!("{path}: {err}"))?;
            let dst = o.join(&path);
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
            }
            std::fs::write(&dst, data).map_err(|e| format!("{}: {e}", dst.display()))?;
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        Some("stfs") if args.len() >= 2 => stfs_cmd(&PathBuf::from(&args[1]), args.get(2).map(Path::new)),
        Some("imports") if args.len() >= 4 => imports_cmd(Path::new(&args[1]), Path::new(&args[2]), Path::new(&args[3])),
        Some("toc") if args.len() >= 2 => toc_cmd(Path::new(&args[1]), args.get(2).map(Path::new)),
        Some("manifest") if args.len() >= 2 => manifest_cmd(&args[1..]),
        Some("strb") if args.len() >= 2 => strb_cmd(&args[1..]),
        Some("mesh") if args.len() >= 2 => mesh_cmd(Path::new(&args[1]), args.get(2).map(Path::new)),
        Some("tex") if args.len() >= 3 => tex_cmd(&args[1..]),
        Some("patch") if args.len() >= 2 => patch_cmd(&args[1..]),
        Some("anim") if args.len() >= 2 => anim_cmd(&args[1..]),
        Some("animorder") if args.len() >= 2 => animorder_cmd(Path::new(&args[1])),
        Some("animraw") if args.len() >= 3 => animraw_cmd(Path::new(&args[1]), args[2].parse().unwrap_or(0)),
        Some("animscan") if args.len() >= 3 => animscan_cmd(Path::new(&args[1]), args[2].parse().unwrap_or(8)),
        Some("skinpair") if args.len() >= 3 => skinpair_cmd(Path::new(&args[1]), Path::new(&args[2])),
        Some("dropcheck") if args.len() >= 3 => dropcheck_cmd(Path::new(&args[1]), Path::new(&args[2])),
        Some("skeleton") if args.len() >= 2 => skeleton_cmd(Path::new(&args[1]), args.get(2).map(Path::new)),
        Some("shaders") if args.len() >= 3 => shaders_cmd(Path::new(&args[1]), Path::new(&args[2])),
        Some("render") if args.len() >= 4 => render_cmd(&args[1..]),
        Some("random") if args.len() >= 5 => random_cmd(&args[1..]),
        Some("driver") if args.len() >= 5 => driver_cmd(&args[1..]),
        _ => Err("usage: avdump stfs <package> [<out-dir>] | imports <xex> <image> <tables-dir> | toc <AvatarAssetPack.toc> [<blob-dir>]".into()),
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// `random <xam.xex.image> <AvatarAssetPack.toc> <mask> <count> [<out-dir>]`: XAM's random avatars (random.rs),
/// each checked against the generator's own rules, with counts of what they wear; written to <out-dir> as
/// NNN.bin when given.
fn random_cmd(a: &[String]) -> Result<(), String> {
    let img = std::fs::read(&a[0]).map_err(|e| format!("{}: {e}", a[0]))?;
    let data = std::fs::read(&a[1]).map_err(|e| format!("{}: {e}", a[1]))?;
    let t = toc::Toc::open(&data)?;
    let mask: u8 = a[2].parse().map_err(|_| "mask: 1 male, 2 female, 3 either")?;
    let count: usize = a[3].parse().map_err(|_| "count")?;
    let g = encore_avatar::random::Generator::new(&img, &t)?;
    let ms = g.generate(&t, mask, count, &mut encore_avatar::random::os_random)?;
    let mut bad = 0;
    let mut worn_by = std::collections::BTreeMap::<u32, [usize; 2]>::new();
    let mut sexes = [0usize; 2];
    for (k, m) in ms.iter().enumerate() {
        let mut err = |s: String| {
            println!("avatar {k}: {s}");
            bad += 1;
        };
        let body_id = &m[0x120..0x130];
        let bt = match u16::from_be_bytes([body_id[4], body_id[5]]) {
            0 => 0,
            1 => 1,
            x => {
                err(format!("body record {x}"));
                continue;
            }
        };
        sexes[bt] += 1;
        // Every id is the stock id of a record the generator may give this body type.
        let mut ids: Vec<(usize, [u8; 16])> = vec![(0x0c, [0; 16]), (0x1c, [0; 16]), (0x2c, [0; 16])];
        ids.extend((0..6).map(|s| (0x3c + 32 * s, [0; 16])));
        ids.extend([(0x120, [0; 16]), (0x140, [0; 16])]);
        ids.extend((0..13).map(|j| (0x160 + 32 * j, [0; 16])));
        let mut have = 0u32;
        for (o, id) in ids.iter_mut() {
            id.copy_from_slice(&m[*o..*o + 16]);
            if id.iter().all(|&b| b == 0) {
                continue;
            }
            let idx = u16::from_be_bytes([id[4], id[5]]) as usize;
            let r = t.rec(idx);
            if *id != avatar::id_of(&t, idx) {
                err(format!("{o:#x}: id {} is not record {idx}'s", toc::guid(id)));
            }
            if r.raw[6] & 3 != 1 || r.raw[5] & (1 << bt) == 0 || r.flags().count_ones() != 1 {
                err(format!("{o:#x}: record {idx} is not one the generator gives"));
            }
            have |= r.flags();
            if *o >= 0x160 {
                worn_by.entry(r.flags()).or_default()[bt] += 1;
            }
        }
        if have & 0x0038_e03f != 0x0038_e03f {
            err(format!("components {have:08x} lack required {:08x}", 0x0038_e03f & !have));
        }
        for o in [4usize, 8] {
            let v = f32::from_bits(u32::from_be_bytes(m[o..o + 4].try_into().unwrap()));
            if ![-1.0, -0.5, 0.0, 0.5, 1.0].contains(&v) {
                err(format!("size {o:#x} = {v}"));
            }
        }
        if let Some(dir) = a.get(4) {
            std::fs::create_dir_all(dir).map_err(|e| format!("{dir}: {e}"))?;
            std::fs::write(Path::new(dir).join(format!("{k:03}.bin")), m).map_err(|e| format!("{dir}: {e}"))?;
        }
    }
    println!("{} avatars: {} male, {} female", ms.len(), sexes[0], sexes[1]);
    for (c, n) in &worn_by {
        println!("  worn {c:08x}: male {:3}  female {:3}", n[0], n[1]);
    }
    println!("rule breaks: {bad}");
    if bad == 0 {
        Ok(())
    } else {
        Err(format!("{bad} rule breaks"))
    }
}

/// Every embedded Xenos shader of an image, disassembled into <out-dir>/<name>.txt.
fn shaders_cmd(img: &Path, out: &Path) -> Result<(), String> {
    let d = std::fs::read(img).map_err(|e| format!("{}: {e}", img.display()))?;
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut seen = std::collections::HashMap::new();
    for s in xenos::find(&d) {
        let n = seen.entry(s.name.clone()).or_insert(0);
        let file = if *n == 0 {
            format!("{}.txt", s.name)
        } else {
            format!("{}_{}.txt", s.name, n)
        };
        *n += 1;
        println!(
            "0x{:x}\t{}\t{}\t{} constants\t{} literals\t{} dwords",
            s.at,
            if s.pixel { "ps" } else { "vs" },
            file,
            s.consts.len(),
            s.literals.len(),
            s.micro.len()
        );
        std::fs::write(out.join(&file), s.disasm()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Renders what a manifest wears from the stock pack, textured with the avatar shaders' colour math, bind pose,
/// three views side by side, as PNG.

/// The block-4 patches of STRB files: target, dropped triangles, replaced vertices.
fn patch_cmd(files: &[String]) -> Result<(), String> {
    for f in files {
        let d = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?;
        let s = strb::Strb::open(&d)?;
        for b in s.blocks()?.iter().filter(|b| b.kind == 4) {
            let p = patch::parse(&d[b.data..b.data + b.len as usize]).map_err(|e| format!("{f}: {e}"))?;
            let maxd = p.dropped.iter().max().copied().unwrap_or(0);
            let maxv = p.vertices.iter().map(|v| v.0).max().unwrap_or(0);
            println!(
                "{f}\ttarget {}\tindex bytes 0x{:x}\tdrops {} (max {maxd})\tvertex bytes 0x{:x}\treplaces {} (max {maxv})",
                toc::guid(&p.target),
                p.target_index_bytes,
                p.dropped.len(),
                p.target_vertex_bytes,
                p.vertices.len()
            );
            println!("		dropped: {:?}", &p.dropped[..p.dropped.len().min(60)]);
            for v in p.vertices.iter().take(3) {
                println!("\t\tv{} {:?} {:08x?}", v.0, v.1, v.2);
            }
        }
    }
    Ok(())
}

/// Animation blocks (type 1): header, track sets, frame sizes.
fn anim_cmd(files: &[String]) -> Result<(), String> {
    for f in files {
        let d = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?;
        let s = strb::Strb::open(&d)?;
        for b in s.blocks()?.iter().filter(|b| b.kind == 1) {
            let data = &d[b.data..b.data + b.len as usize];
            let a = anim::parse(data)?;
            println!("{f}\tlen {}\theader {:?}", b.len, a.header);
            let bounds = [(0usize, a.header[6] as usize), (a.header[6] as usize, a.header[8] as usize)];
            for (k, ts) in a.sets.iter().enumerate() {
                let bits = (bounds[k].1 - bounds[k].0) * 8;
                let frames = if ts.frame_bits > 0 {
                    (bits.saturating_sub(ts.data_bit)) as f64 / ts.frame_bits as f64
                } else {
                    0.0
                };
                println!(
                    "\tset {k}: first {}, {} bones, {} bits per frame, data at bit {}, section {} bits -> {:.3} frames",
                    ts.first, ts.bones, ts.frame_bits, ts.data_bit, bits, frames
                );
                for (bi, q) in
                    ts.q.iter()
                        .enumerate()
                        .take(std::env::var("AVDUMP_BONES").ok().and_then(|v| v.parse().ok()).unwrap_or(3))
                {
                    println!("\t\tbone {bi}: {:?}", q.iter().map(|c| (c.scale, c.off, c.w)).collect::<Vec<_>>());
                }
            }
            // AVDUMP_ROOT: bone 0's translation, rotation and scale channels per frame of the first track set.
            if std::env::var_os("AVDUMP_ROOT").is_some() {
                if let (Some(ts), Some(s1)) = (a.sets.first(), data.get(0x28..0x28 + a.header[6] as usize)) {
                    for fr in 0..ts.first as usize {
                        let c = ts.frame(s1, fr);
                        if let Some(r) = c.first() {
                            println!("\t\troot {fr:3}: t {:?} r {:?} s {:?}", r[0], r[1], r[2]);
                        }
                    }
                }
            }
            // The face track (section 4), as runs of equal frames.
            if let Some(s4) = anim::section4(data, &a.header) {
                let fc = anim::face(s4);
                println!("\tface: {} frames, (width, bias) {:?}", fc.frames, fc.ch);
                let mut run: Option<(usize, [u32; 5])> = None;
                for i in 0..=fc.frames {
                    let v = fc.at(s4, i);
                    match (run, v) {
                        (Some((s, r)), Some(v)) if r == v => run = Some((s, r)),
                        (prev, v) => {
                            if let Some((s, r)) = prev {
                                println!("\t\tframes {s:3}-{:3}: {r:?}", i - 1);
                            }
                            run = v.map(|v| (i, v));
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

/// XAM's skeleton (version 2 at 0x81633D98, 538 bytes) from an unpacked xam.xex image; with a body STRB, each
/// bone's bind position next to the weighted centre of the vertices it moves.
fn skeleton_cmd(xam: &Path, body: Option<&Path>) -> Result<(), String> {
    let img = std::fs::read(xam).map_err(|e| format!("{}: {e}", xam.display()))?;
    let base = 0x815f_0000usize;
    let blob = img.get(0x8163_3d98 - base..0x8163_3d98 - base + 0x21a).ok_or("image too small")?;
    let bones = skeleton::parse(blob)?;
    let lr: Vec<skeleton::Quat> = bones.iter().map(|b| skeleton::quat(b.r)).collect();
    let lt: Vec<[f32; 3]> = bones.iter().map(|b| b.t).collect();
    let w = skeleton::world(&bones, &lr, &lt);
    let mut cent = vec![([0f64; 3], 0f64); bones.len()];
    if let Some(bp) = body {
        let d = std::fs::read(bp).map_err(|e| format!("{}: {e}", bp.display()))?;
        let s = strb::Strb::open(&d)?;
        if let Some(b) = s.blocks()?.into_iter().find(|b| b.kind == 3) {
            let raw = strb::unpack(&d[b.data..b.data + b.len as usize])?;
            let m = mesh::parse(&raw)?;
            for sm in &m.subs {
                for (i, p) in sm.pos.iter().enumerate() {
                    let (wt, ix) = (sm.fields[i][1].to_le_bytes(), sm.fields[i][2].to_le_bytes());
                    for k in 0..4 {
                        let bi = ix[k] as usize;
                        if wt[k] > 0 && bi < cent.len() {
                            let f = wt[k] as f64 / 255.0;
                            for c in 0..3 {
                                cent[bi].0[c] += p[c] as f64 * f;
                            }
                            cent[bi].1 += f;
                        }
                    }
                }
            }
        }
    }
    println!("{} bones", bones.len());
    for (i, b) in bones.iter().enumerate() {
        let c = if cent[i].1 > 0.0 {
            format!(
                "{:.3} {:.3} {:.3} (w {:.0})",
                cent[i].0[0] / cent[i].1,
                cent[i].0[1] / cent[i].1,
                cent[i].0[2] / cent[i].1,
                cent[i].1
            )
        } else {
            "-".into()
        };
        println!(
            "{i:2} parent {:>2}  t {:7.3} {:7.3} {:7.3}  r {:6.3} {:6.3} {:6.3}  world {:6.3} {:6.3} {:6.3}  verts {c}",
            b.parent.map(|p| p.to_string()).unwrap_or("-".into()),
            b.t[0],
            b.t[1],
            b.t[2],
            b.r[0],
            b.r[1],
            b.r[2],
            w[i].1[0],
            w[i].1[1],
            w[i].1[2]
        );
    }
    Ok(())
}

fn arg<'a>(args: &'a [String], name: &str) -> Option<&'a String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1))
}

/// XAM's version-2 skeleton (0x81633D98, 538 bytes) from an unpacked xam.xex image.
fn xam_skeleton(path: &Path) -> Result<Vec<skeleton::Bone>, String> {
    let img = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let at = 0x8163_3d98 - 0x815f_0000;
    skeleton::parse(img.get(at..at + 0x21a).ok_or("image too small")?)
}

/// Renders what a manifest wears from the stock pack, textured with the avatar shaders' colour math, four views
/// side by side, as PNG. Options: --head (head, hair and headwear only), --xam <xam.xex.image> --anim <record>
/// [--frame <n>] (pose with a stock animation on XAM's skeleton).
fn render_cmd(args: &[String]) -> Result<(), String> {
    let (manifest_path, toc_path, out) = (Path::new(&args[0]), Path::new(&args[1]), Path::new(&args[2]));
    let m = std::fs::read(manifest_path).map_err(|e| format!("{}: {e}", manifest_path.display()))?;
    let td = std::fs::read(toc_path).map_err(|e| format!("{}: {e}", toc_path.display()))?;
    let t = toc::Toc::open(&td)?;
    let (mut parts, log) = avatar::build(&m, &t)?;
    for l in log {
        println!("{l}");
    }
    if let Some(xam) = arg(args, "--xam") {
        let bones = xam_skeleton(Path::new(xam))?;
        let mut rot = vec![[0.0, 0.0, 0.0, 1.0]; bones.len()];
        let mut dt = vec![[0.0; 3]; bones.len()];
        if let Some(ai) = arg(args, "--anim") {
            let idx: usize = ai.parse().map_err(|_| "--anim takes a record index")?;
            let (bo, bs) = t.rec(idx).blob();
            let blob = &td[bo as usize..(bo + bs) as usize];
            let s = strb::Strb::open(blob)?;
            let b = s
                .blocks()?
                .into_iter()
                .find(|b| b.kind == 1)
                .ok_or("that record has no animation block")?;
            let data = &blob[b.data..b.data + b.len as usize];
            let a = anim::parse(data)?;
            let frame: usize = arg(args, "--frame")
                .and_then(|f| f.parse().ok())
                .unwrap_or(0)
                .min(a.sets[0].first.saturating_sub(1) as usize);
            let section = &data[0x28..0x28 + a.header[6] as usize];
            let ts = &a.sets[0];
            for bi in 0..bones.len().min(ts.bones) {
                let c = ts.sample(section, frame, bi);
                dt[bi] = c[0];
                rot[bi] = skeleton::exp(c[1]);
            }
            println!(
                "animation #{idx} \"{}\": frame {frame} of {}, {} fps",
                t.string(t.rec(idx).name_off(1)),
                ts.first,
                f32::from_bits(a.header[1])
            );
        }
        // Body size from the manifest (+0x04 width, +0x08 height); --width / --height override them.
        let fl = |o: usize| f32::from_bits(u32::from_be_bytes([m[o], m[o + 1], m[o + 2], m[o + 3]]));
        let width = arg(args, "--width").and_then(|v| v.parse().ok()).unwrap_or(fl(4));
        let height = arg(args, "--height").and_then(|v| v.parse().ok()).unwrap_or(fl(8));
        let female = u16::from_be_bytes([m[0x124], m[0x125]]) == 1;
        let (scale, root_pos) = skeleton::body_size(width, height, female);
        println!("body size: width {width}, height {height}, {}", if female { "female" } else { "male" });
        let bind = skeleton::bind_positions(&bones);
        let posed = skeleton::pose_scaled(&bones, &rot, &dt, &scale, root_pos);
        for p in parts.iter_mut() {
            for v in p.verts.iter_mut() {
                let (pos, n) = skeleton::skin_m(&bind, &posed, &v.skin, v.pos, v.nrm);
                v.pos = pos;
                v.nrm = n;
            }
        }
    }
    if let Some(only) = arg(args, "--only").and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok()) {
        parts.retain(|p| p.mask == only);
    }
    if args.iter().any(|a| a == "--head") {
        parts.retain(|p| p.mask == 1 || p.mask == 4 || p.mask == 0x40);
    }
    let (w, h, rgba) = shade::render(&parts, &[0.0, 30.0, 90.0, 180.0], 640);
    std::fs::write(out, png::rgba(w, h, &rgba)).map_err(|e| format!("{}: {e}", out.display()))
}

/// Scores data orderings of an animation by how smooth the decoded channels are frame to frame.
fn animorder_cmd(file: &Path) -> Result<(), String> {
    let d = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let s = strb::Strb::open(&d)?;
    let b = s.blocks()?.into_iter().find(|b| b.kind == 1).ok_or("no animation block")?;
    let data = &d[b.data..b.data + b.len as usize];
    let a = anim::parse(data)?;
    let ts = &a.sets[0];
    let sec = &data[0x28..0x28 + a.header[6] as usize];
    let bits = mesh::Bits::new(sec);
    let frames = ts.first as usize;
    let bone_bits: Vec<[usize; 3]> = ts.q.iter().map(|q| [q[0].bits(), q[1].bits(), q[2].bits()]).collect();
    // offset of (frame, bone, channel) under each layout
    let layouts: Vec<(&str, Box<dyn Fn(usize, usize, usize) -> usize>)> = vec![
        (
            "frame/bone/channel",
            Box::new(|f, b, c| {
                ts.data_bit
                    + f * ts.frame_bits
                    + bone_bits[..b].iter().map(|x| x.iter().sum::<usize>()).sum::<usize>()
                    + bone_bits[b][..c].iter().sum::<usize>()
            }),
        ),
        (
            "frame/channel/bone",
            Box::new(|f, b, c| {
                let before_ch: usize = (0..c).map(|cc| bone_bits.iter().map(|x| x[cc]).sum::<usize>()).sum();
                ts.data_bit + f * ts.frame_bits + before_ch + bone_bits[..b].iter().map(|x| x[c]).sum::<usize>()
            }),
        ),
        (
            "bone/frame/channel",
            Box::new(|f, b, c| {
                ts.data_bit
                    + bone_bits[..b].iter().map(|x| x.iter().sum::<usize>() * frames).sum::<usize>()
                    + f * bone_bits[b].iter().sum::<usize>()
                    + bone_bits[b][..c].iter().sum::<usize>()
            }),
        ),
        (
            "channel/bone/frame",
            Box::new(|f, b, c| {
                let before_ch: usize = (0..c).map(|cc| bone_bits.iter().map(|x| x[cc]).sum::<usize>() * frames).sum();
                ts.data_bit + before_ch + bone_bits[..b].iter().map(|x| x[c] * frames).sum::<usize>() + f * bone_bits[b][c]
            }),
        ),
    ];
    for (name, off) in &layouts {
        let mut total = 0f64;
        let mut n = 0usize;
        for bo in 0..ts.bones {
            if bone_bits[bo][1] == 0 {
                continue;
            }
            let mut prev = None;
            for f in 0..frames {
                let v = ts.q[bo][1].decode(&bits, off(f, bo, 1));
                if let Some(p) = prev {
                    let p: [f32; 3] = p;
                    total += ((v[0] - p[0]).abs() + (v[1] - p[1]).abs() + (v[2] - p[2]).abs()) as f64;
                    n += 1;
                }
                prev = Some(v);
            }
        }
        println!("{name:20} mean frame-to-frame change of rotation channels {:.5}", total / n.max(1) as f64);
    }
    Ok(())
}

/// Raw quantized integers of one bone's rotation channel over frames (frame/bone/channel layout).
fn animraw_cmd(file: &Path, bone: usize) -> Result<(), String> {
    let d = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let s = strb::Strb::open(&d)?;
    let b = s.blocks()?.into_iter().find(|b| b.kind == 1).ok_or("no animation block")?;
    let data = &d[b.data..b.data + b.len as usize];
    let a = anim::parse(data)?;
    let ts = &a.sets[0];
    let sec = &data[0x28..0x28 + a.header[6] as usize];
    let bits = mesh::Bits::new(sec);
    let q = &ts.q[bone];
    println!("bone {bone}: widths {:?} {:?} {:?}", q[0].w, q[1].w, q[2].w);
    let pre: usize = ts.q[..bone].iter().map(|x| x.iter().map(|c| c.bits()).sum::<usize>()).sum();
    for f in 0..(ts.first as usize).min(24) {
        let at = ts.data_bit + f * ts.frame_bits + pre + q[0].bits();
        let w = q[1].w;
        let (x, y, z) = (bits.get(at, w[0]), bits.get(at + w[0], w[1]), bits.get(at + w[0] + w[1], w[2]));
        let v = q[1].decode(&bits, at);
        println!("f{f:3}  q {x:6} {y:6} {z:6}   v {:8.4} {:8.4} {:8.4}", v[0], v[1], v[2]);
    }
    Ok(())
}

/// For every bit offset inside a frame, how smooth a `width`-bit read is across frames (mean |delta| / range).
fn animscan_cmd(file: &Path, width: usize) -> Result<(), String> {
    let d = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let s = strb::Strb::open(&d)?;
    let b = s.blocks()?.into_iter().find(|b| b.kind == 1).ok_or("no animation block")?;
    let data = &d[b.data..b.data + b.len as usize];
    let a = anim::parse(data)?;
    let ts = &a.sets[0];
    let sec = &data[0x28..0x28 + a.header[6] as usize];
    let bits = mesh::Bits::new(sec);
    let frames = ts.first as usize;
    let mut line = String::new();
    for o in 0..ts.frame_bits.saturating_sub(width) {
        let vals: Vec<f64> = (0..frames).map(|f| bits.get(ts.data_bit + f * ts.frame_bits + o, width) as f64).collect();
        let mean_d = vals.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>() / (frames - 1) as f64;
        let score = mean_d / (1u64 << width) as f64;
        line.push(if score < 0.01 {
            '#'
        } else if score < 0.05 {
            '+'
        } else if score < 0.15 {
            '.'
        } else {
            ' '
        });
    }
    for (i, c) in line.as_bytes().chunks(100).enumerate() {
        println!("{:4} {}", i * 100, String::from_utf8_lossy(c));
    }
    Ok(())
}

/// For vertices with several bone weights, how far the weighted bones' joints are from the vertex under the two
/// possible pairings of weight bytes and index bytes (same order, or one reversed). Smaller is right.
fn skinpair_cmd(xam: &Path, body: &Path) -> Result<(), String> {
    let bones = xam_skeleton(xam)?;
    let bind = skeleton::bind_positions(&bones);
    let d = std::fs::read(body).map_err(|e| format!("{}: {e}", body.display()))?;
    let s = strb::Strb::open(&d)?;
    let b = s.blocks()?.into_iter().find(|b| b.kind == 3).ok_or("no mesh")?;
    let raw = strb::unpack(&d[b.data..b.data + b.len as usize])?;
    let m = mesh::parse(&raw)?;
    let (mut same, mut rev, mut n) = (0f64, 0f64, 0usize);
    for sm in &m.subs {
        for (i, p) in sm.pos.iter().enumerate() {
            let (w, ix) = (sm.fields[i][1].to_le_bytes(), sm.fields[i][2].to_le_bytes());
            if w.iter().filter(|&&x| x > 0).count() < 2 {
                continue;
            }
            let dist = |bi: u8| {
                let q = bind.get(bi as usize).copied().unwrap_or([0.0; 3]);
                (((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)) as f64).sqrt()
            };
            for k in 0..4 {
                let wf = w[k] as f64 / 255.0;
                same += wf * dist(ix[k]);
                rev += wf * dist(ix[3 - k]);
            }
            n += 1;
        }
    }
    println!(
        "{n} blended vertices: weighted joint distance same order {:.4}, reversed {:.4}",
        same / n as f64,
        rev / n as f64
    );
    Ok(())
}

/// Where a template's dropped triangles sit on its target body: centroid bounds under a few index readings.
fn dropcheck_cmd(template: &Path, body: &Path) -> Result<(), String> {
    let td = std::fs::read(template).map_err(|e| format!("{}: {e}", template.display()))?;
    let ts = strb::Strb::open(&td)?;
    let tb = ts.blocks()?.into_iter().find(|b| b.kind == 4).ok_or("no patch")?;
    let p = patch::parse(&td[tb.data..tb.data + tb.len as usize])?;
    let d = std::fs::read(body).map_err(|e| format!("{}: {e}", body.display()))?;
    let s = strb::Strb::open(&d)?;
    let b = s.blocks()?.into_iter().find(|b| b.kind == 3).ok_or("no mesh")?;
    let raw = strb::unpack(&d[b.data..b.data + b.len as usize])?;
    let m = mesh::parse(&raw)?;
    let sm = &m.subs[0];
    let tri = |t: usize| -> Option<[f32; 3]> {
        let i = sm.idx.get(3 * t..3 * t + 3)?;
        let a = [sm.pos[i[0] as usize], sm.pos[i[1] as usize], sm.pos[i[2] as usize]];
        Some([0, 1, 2].map(|k| (a[0][k] + a[1][k] + a[2][k]) / 3.0))
    };
    let report = |name: &str, ids: Vec<usize>| {
        let cs: Vec<[f32; 3]> = ids.iter().filter_map(|&t| tri(t)).collect();
        let n = cs.len().max(1) as f32;
        let mean = [0, 1, 2].map(|k| cs.iter().map(|c| c[k]).sum::<f32>() / n);
        let ymin = cs.iter().map(|c| c[1]).fold(f32::MAX, f32::min);
        let ymax = cs.iter().map(|c| c[1]).fold(f32::MIN, f32::max);
        let xabs = cs.iter().map(|c| c[0].abs()).fold(0f32, f32::max);
        println!(
            "{name:28} n {:4}  mean {:6.3} {:6.3} {:6.3}  y {:6.3}..{:6.3}  max|x| {:5.3}",
            cs.len(),
            mean[0],
            mean[1],
            mean[2],
            ymin,
            ymax,
            xabs
        );
    };
    let ids: Vec<usize> = p.dropped.iter().map(|&v| v as usize).collect();
    report("as triangle index", ids.clone());
    report("as index position / 3", ids.iter().map(|v| v / 3).collect());
    let ntri = sm.idx.len() / 3;
    report("as triangle, reversed", ids.iter().map(|v| ntri - 1 - v).collect());
    report("all triangles", (0..ntri).collect());
    Ok(())
}

/// `driver <manifest> <AvatarAssetPack.toc> <xam.xex.image> <out-dir> [--tex <size>]`: an avatar as a driver
/// model's source for another engine, written to <out-dir>:
///   avatar.json  the skeleton (71 bones: name, parent, joint position with the manifest's body size applied) and
///                every part (one per material: asset name, component mask, shader, transparency, texture file,
///                positions and normals in the sized bind pose, first UV set, four (bone, weight) pairs, triangles)
///   partNN.png   each part's surface colour (the avatar shaders' colour math before light, `bake`), the head with
///                the neutral face (expression slice 0)
/// Positions are the avatar library's model space: metres (reading), y up, the avatar facing +z, its left at +x.
fn driver_cmd(args: &[String]) -> Result<(), String> {
    let (manifest_path, toc_path, xam, out) = (Path::new(&args[0]), Path::new(&args[1]), Path::new(&args[2]), Path::new(&args[3]));
    let tex = arg(args, "--tex").and_then(|v| v.parse().ok()).unwrap_or(512usize);
    let m = std::fs::read(manifest_path).map_err(|e| format!("{}: {e}", manifest_path.display()))?;
    let td = std::fs::read(toc_path).map_err(|e| format!("{}: {e}", toc_path.display()))?;
    let t = toc::Toc::open(&td)?;
    let (mut parts, log) = avatar::build(&m, &t)?;
    for l in &log {
        println!("{l}");
    }
    let bones = xam_skeleton(xam)?;
    let fl = |o: usize| f32::from_bits(u32::from_be_bytes([m[o], m[o + 1], m[o + 2], m[o + 3]]));
    let (width, height) = (fl(4), fl(8));
    let female = u16::from_be_bytes([m[0x124], m[0x125]]) == 1;
    let (scale, root_pos) = skeleton::body_size(width, height, female);
    let rot = vec![[0.0, 0.0, 0.0, 1.0]; bones.len()];
    let dt = vec![[0.0; 3]; bones.len()];
    let bind = skeleton::bind_positions(&bones);
    let sized = skeleton::pose_scaled(&bones, &rot, &dt, &scale, root_pos);
    println!("body size: width {width}, height {height}, {}", if female { "female" } else { "male" });
    // Names of worn parts by component mask, from the manifest's asset list.
    let mut names = std::collections::HashMap::new();
    for i in 0..15 {
        let o = 0x120 + 32 * i;
        if let Some(a) = avatar::stock(&t, &m[o..o + 16]) {
            names.entry(a.mask).or_insert(a.name.clone());
        }
    }
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut usage = vec![0f64; bones.len()];
    let mut js = String::from("{\n");
    js.push_str(&format!(
        "\"female\": {female},\n\"width\": {width},\n\"height\": {height},\n\"bones\": [\n"
    ));
    for (i, b) in bones.iter().enumerate() {
        let p = sized[i].1;
        js.push_str(&format!(
            "  {{\"name\": \"{}\", \"parent\": {}, \"pos\": [{}, {}, {}]}}{}\n",
            skeleton::NAMES.get(i).copied().unwrap_or("?"),
            b.parent.map(|p| p as i64).unwrap_or(-1),
            p[0],
            p[1],
            p[2],
            if i + 1 < bones.len() { "," } else { "" }
        ));
    }
    js.push_str("],\n\"parts\": [\n");
    let np = parts.len();
    for (k, p) in parts.iter_mut().enumerate() {
        for v in p.verts.iter_mut() {
            let (pos, n) = skeleton::skin_m(&bind, &sized, &v.skin, v.pos, v.nrm);
            v.pos = pos;
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
            v.nrm = [n[0] / l, n[1] / l, n[2] / l];
            for &(b, w) in &v.skin {
                if (b as usize) < usage.len() {
                    usage[b as usize] += w as f64;
                }
            }
        }
        let size = if p.mask == 1 { tex * 2 } else { tex };
        let b = bake::bake(p, size, size);
        let file = format!("part{k:02}.png");
        std::fs::write(out.join(&file), png::rgba(b.w, b.h, &b.rgba)).map_err(|e| format!("{file}: {e}"))?;
        let (shader, transparent, shiny) = match &p.mat {
            shade::Mat::Body { transparency, reflect, .. } => (
                if transparency.is_some() { "body_transparent" } else { "body" },
                transparency.is_some(),
                reflect.is_some(),
            ),
            shade::Mat::Head { .. } => ("head", false, false),
        };
        let name = names.get(&p.mask).cloned().unwrap_or_default();
        println!(
            "part {k:2}: mask {:08x} \"{name}\" {shader}: {} vertices, {} triangles, {file} {size}px, {} texels in conflict, {} UVs outside 0..1",
            p.mask,
            p.verts.len(),
            p.tris.len(),
            b.conflicts,
            b.outside
        );
        let f3 = |v: [f32; 3]| format!("[{:.5},{:.5},{:.5}]", v[0], v[1], v[2]);
        let list = |it: Vec<String>| it.join(",");
        js.push_str(&format!(
            "  {{\"name\": \"{}\", \"mask\": {}, \"shader\": \"{shader}\", \"transparent\": {transparent}, \"shiny\": {shiny}, \"texture\": \"{file}\",\n",
            name.replace('"', "'"), p.mask
        ));
        js.push_str(&format!("   \"pos\": [{}],\n", list(p.verts.iter().map(|v| f3(v.pos)).collect())));
        js.push_str(&format!("   \"nrm\": [{}],\n", list(p.verts.iter().map(|v| f3(v.nrm)).collect())));
        js.push_str(&format!(
            "   \"uv\": [{}],\n",
            list(
                p.verts
                    .iter()
                    .map(|v| v.uv.first().map(|u| format!("[{:.6},{:.6}]", u[0], u[1])).unwrap_or("[0,0]".into()))
                    .collect()
            )
        ));
        js.push_str(&format!(
            "   \"joints\": [{}],\n",
            list(
                p.verts
                    .iter()
                    .map(|v| format!("[{},{},{},{}]", v.skin[0].0, v.skin[1].0, v.skin[2].0, v.skin[3].0))
                    .collect()
            )
        ));
        js.push_str(&format!(
            "   \"weights\": [{}],\n",
            list(
                p.verts
                    .iter()
                    .map(|v| format!("[{:.4},{:.4},{:.4},{:.4}]", v.skin[0].1, v.skin[1].1, v.skin[2].1, v.skin[3].1))
                    .collect()
            )
        ));
        js.push_str(&format!(
            "   \"tris\": [{}]}}{}\n",
            list(p.tris.iter().map(|t| format!("[{},{},{}]", t[0], t[1], t[2])).collect()),
            if k + 1 < np { "," } else { "" }
        ));
    }
    js.push_str("]\n}\n");
    std::fs::write(out.join("avatar.json"), js).map_err(|e| format!("avatar.json: {e}"))?;
    println!("weight per bone (sum over vertices):");
    for (i, u) in usage.iter().enumerate() {
        println!("  {i:2} {:<20} {u:8.1}", skeleton::NAMES[i]);
    }
    Ok(())
}
