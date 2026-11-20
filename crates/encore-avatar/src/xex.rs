//! XEX2 headers: the optional-header keys, the import libraries and the export table of a module whose memory
//! image is already unpacked (Encore's `xurdump xex` writes it). Layouts as Xenia (xenia-project/xenia,
//! BSD-3-Clause, `src/xenia/kernel/util/xex2_info.h`) declares them; ordinal names from Xenia's
//! `xam_table.inc` / `xboxkrnl_table.inc`.

use std::collections::HashMap;

fn be32(d: &[u8], o: usize) -> Result<u32, String> {
    d.get(o..o + 4)
        .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| format!("read past the end at 0x{o:x}"))
}
fn be16(d: &[u8], o: usize) -> Result<u16, String> {
    d.get(o..o + 2)
        .map(|b| u16::from_be_bytes([b[0], b[1]]))
        .ok_or_else(|| format!("read past the end at 0x{o:x}"))
}

pub fn header_value(x: &[u8], key: u32) -> Result<Option<u32>, String> {
    if x.get(0..4) != Some(b"XEX2") {
        return Err("not an XEX2 file".into());
    }
    let n = be32(x, 0x14)? as usize;
    for i in 0..n {
        if be32(x, 0x18 + 8 * i)? == key {
            return Ok(Some(be32(x, 0x1c + 8 * i)?));
        }
    }
    Ok(None)
}

/// Ordinal names from Xenia's export tables (`XE_EXPORT(lib, 0xORD, Name, kind)` lines).
pub fn load_names(table_dir: &std::path::Path) -> HashMap<(String, u32), String> {
    let mut m = HashMap::new();
    for lib in ["xam", "xboxkrnl"] {
        let Ok(t) = std::fs::read_to_string(table_dir.join(format!("{lib}_table.inc"))) else {
            continue;
        };
        for line in t.lines() {
            let Some(rest) = line.trim().strip_prefix("XE_EXPORT(") else { continue };
            let f: Vec<&str> = rest.split(',').map(str::trim).collect();
            if f.len() >= 3 {
                if let Ok(o) = u32::from_str_radix(f[1].trim_start_matches("0x"), 16) {
                    m.insert((f[0].to_string(), o), f[2].to_string());
                }
            }
        }
    }
    m
}

fn short_lib(name: &str) -> String {
    let n = name.to_ascii_lowercase();
    n.trim_end_matches(".xex").trim_end_matches(".exe").to_string()
}

/// (record address, record type, library, ordinal, name) for every import record.
pub fn imports(x: &[u8], img: &[u8], base: u32, names: &HashMap<(String, u32), String>) -> Result<Vec<(u32, u32, String, u32, String)>, String> {
    let Some(at) = header_value(x, 0x0001_03ff)? else {
        return Ok(Vec::new());
    };
    let at = at as usize;
    let total = be32(x, at)? as usize;
    let st = be32(x, at + 4)? as usize;
    let libs: Vec<String> = String::from_utf8_lossy(&x[at + 12..at + 12 + st])
        .split('\0')
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    let mut o = at + 12 + st;
    let mut out = Vec::new();
    while o < at + total {
        let sz = be32(x, o)? as usize;
        if sz == 0 {
            break;
        }
        let ni = be16(x, o + 0x24)? as usize;
        let cnt = be16(x, o + 0x26)? as usize;
        let lib = libs.get(ni).cloned().unwrap_or_default();
        let short = short_lib(&lib);
        for j in 0..cnt {
            let addr = be32(x, o + 0x28 + 4 * j)?;
            let w = be32(img, (addr - base) as usize)?;
            let (ty, ord) = (w >> 24, w & 0xffff);
            let nm = names.get(&(short.clone(), ord)).cloned().unwrap_or_else(|| format!("{short}_{ord}"));
            out.push((addr, ty, short.clone(), ord, nm));
        }
        o += sz;
    }
    Ok(out)
}

/// (address, ordinal) for every export of the module (header key 0x00E10402 points at the table in memory).
pub fn exports(x: &[u8], img: &[u8], base: u32) -> Result<Vec<(u32, u32)>, String> {
    let Some(t) = header_value(x, 0x00e1_0402)? else { return Ok(Vec::new()) };
    let t = (t - base) as usize;
    // magic[3], module number[2], version[3], image base, count, base ordinal, then the offsets.
    // The table keeps the image base shifted right by 16.
    let img_base = be32(img, t + 0x20)? << 16;
    let count = be32(img, t + 0x24)? as usize;
    let first = be32(img, t + 0x28)?;
    let mut out = Vec::new();
    for i in 0..count {
        let off = be32(img, t + 0x2c + 4 * i)?;
        if off != 0 {
            out.push((img_base + off, first + i as u32));
        }
    }
    Ok(out)
}
