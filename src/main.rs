//! avdump: the Xbox 360 Avatar Editor's files, read from a dump on this PC (nothing from a console is in this repository).
//!
//!   avdump stfs <package> [<out-dir>]   list an STFS package (CON/LIVE/PIRS), or extract every file into <out-dir>
//!   avdump imports <xex> <image> <tables-dir>
//!                                       every import record (address, type, lib, ordinal, name) and every export
//!                                       (address, 2, self, ordinal, name) as TSV; names from Xenia's *_table.inc

mod manifest;
mod mesh;
mod render;
mod stfs;

/// Renders the stock meshes a manifest wears (body, head, worn assets), from the pack, in the bind pose.
fn render_cmd(manifest_path: &Path, toc_path: &Path, out: &Path) -> Result<(), String> {
    let m = std::fs::read(manifest_path).map_err(|e| format!("{}: {e}", manifest_path.display()))?;
    let td = std::fs::read(toc_path).map_err(|e| format!("{}: {e}", toc_path.display()))?;
    let t = toc::Toc::open(&td)?;
    let mut parts = Vec::new();
    let palette = [
        [0.85, 0.66, 0.50],
        [0.90, 0.75, 0.60],
        [0.35, 0.25, 0.20],
        [0.30, 0.45, 0.80],
        [0.25, 0.30, 0.45],
        [0.80, 0.80, 0.80],
        [0.75, 0.30, 0.35],
        [0.40, 0.70, 0.40],
    ];
    // Body, head and the worn list (entries 0..14 from 0x120); the second list from 0x300 is not worn.
    for i in 0..15 {
        let o = 0x120 + 32 * i;
        let id = &m[o..o + 16];
        if id.iter().all(|&b| b == 0) || id[8..16] != manifest::STOCK_TAIL {
            continue;
        }
        let idx = u16::from_be_bytes([id[4], id[5]]) as usize;
        if idx >= t.count {
            continue;
        }
        let (bo, bs) = t.rec(idx).blob();
        let blob = &td[bo as usize..(bo + bs) as usize];
        let s = strb::Strb::open(blob)?;
        let mut tris = Vec::new();
        // Hair carries a second mesh for wearing a hat; draw only the first.
        if let Some(b) = s.blocks()?.iter().find(|b| b.kind == 3) {
            let raw = strb::unpack(&blob[b.data..b.data + b.len as usize])?;
            let mesh = mesh::parse(&raw)?;
            for sm in &mesh.subs {
                for f in sm.idx.chunks(3) {
                    if f.len() == 3 {
                        tris.push([sm.pos[f[0] as usize], sm.pos[f[1] as usize], sm.pos[f[2] as usize]]);
                    }
                }
            }
        }
        println!("#{idx} \"{}\": {} triangles", t.string(t.rec(idx).name_off(1)), tris.len());
        parts.push(render::Part { tris, rgb: palette[parts.len() % palette.len()] });
    }
    std::fs::write(out, render::bmp(&parts, &[0.0, 90.0, 180.0], 640)).map_err(|e| format!("{}: {e}", out.display()))
}
mod strb;
mod toc;
mod xex;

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
    let files: Vec<&String> = args.iter().enumerate().filter(|(i, a)| *a != "--unpack" && (*i == 0 || args[i - 1] != "--unpack")).map(|(_, a)| a).collect();
    for f in files {
        let d = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?;
        let s = match strb::Strb::open(&d) {
            Ok(s) => s,
            Err(e) => {
                println!("{f}\tERROR\t{e}");
                continue;
            }
        };
        let fmt = if s.format == strb::AVATAR_FORMAT { format!("avatar/v{}", s.version) } else { toc::guid(&s.format) };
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
    println!("# version {}, {} records, {} name slots, pack {}", t.version, t.count, t.slots, toc::guid(&d[0..16]));
    println!("# idx\tflags\ttag\tid\tw98\tblob_off\tblob_size\tmagic\textra\tname0\tname1");
    for i in 0..t.count {
        let r = t.rec(i);
        let (bo, bs) = r.blob();
        let magic = d.get(bo as usize..bo as usize + 4).map(|m| String::from_utf8_lossy(m).into_owned()).unwrap_or_default();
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
            let blob = d.get(bo as usize..(bo + bs) as usize).ok_or_else(|| format!("record {i}: blob past the end"))?;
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
    let me = if me.contains("xam") { "xam" } else if me.contains("xboxkrnl") { "xboxkrnl" } else { "" };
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
        Some("render") if args.len() >= 4 => render_cmd(Path::new(&args[1]), Path::new(&args[2]), Path::new(&args[3])),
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
