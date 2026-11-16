//! XUIZ packs (.xzp) and XUIS string tables (.xus). An unpacked XEX image carries its packs as resources; every XUIZ in a file whose
//! declared size fits is extracted.

use std::path::Path;

fn be32(d: &[u8], at: usize) -> Option<u32> {
    d.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

fn be16(d: &[u8], at: usize) -> Option<u16> {
    d.get(at..at + 2).map(|b| u16::from_be_bytes([b[0], b[1]]))
}

pub struct Entry {
    pub name: String,
    pub data: Vec<u8>,
}

/// One pack starting at `d[0]` ("XUIZ"). Names are UTF-16BE (version 1) or single-byte (version 3): whichever reads the table exactly.
pub fn parse(d: &[u8]) -> Result<Vec<Entry>, String> {
    let size = be32(d, 8).ok_or("short header")? as usize;
    let table = be32(d, 16).ok_or("short header")? as usize;
    if size > d.len() {
        return Err(format!("declared size {size} past the end ({})", d.len()));
    }
    let d = &d[..size];
    let (head, end) = (22usize, 22 + table);
    let try_width = |w: usize| -> Option<Vec<(String, usize, usize)>> {
        let mut pos = head;
        let mut out = Vec::new();
        while pos + 9 <= end {
            let (sz, off, n) = (be32(d, pos)? as usize, be32(d, pos + 4)? as usize, d[pos + 8] as usize);
            let raw = d.get(pos + 9..pos + 9 + n * w)?;
            let name = if w == 2 {
                String::from_utf16(&raw.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect::<Vec<_>>()).ok()?
            } else {
                String::from_utf8(raw.to_vec()).ok()?
            };
            out.push((name, off, sz));
            pos += 9 + n * w;
        }
        (pos == end).then_some(out)
    };
    let names = try_width(2)
        .or_else(|| try_width(1))
        .ok_or("the name table reads neither as UTF-16BE nor single-byte")?;
    names
        .into_iter()
        .map(|(name, off, sz)| {
            d.get(end + off..end + off + sz)
                .map(|b| Entry {
                    name: name.clone(),
                    data: b.to_vec(),
                })
                .ok_or(format!("{name}: data past the end"))
        })
        .collect()
}

pub fn extract_all(file: &Path, out: &Path) -> Result<(), String> {
    let d = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let mut n = 0;
    let mut at = 0;
    while let Some(i) = d[at..].windows(4).position(|w| w == b"XUIZ") {
        let start = at + i;
        at = start + 4;
        let Ok(entries) = parse(&d[start..]) else { continue };
        let dir = out.join(format!("xzp{n}"));
        n += 1;
        for e in &entries {
            let p = dir.join(e.name.replace('\\', "/"));
            std::fs::create_dir_all(p.parent().unwrap()).map_err(|x| x.to_string())?;
            std::fs::write(&p, &e.data).map_err(|x| x.to_string())?;
        }
        println!("{} at {start:#x}: {} files", dir.display(), entries.len());
    }
    if n == 0 {
        return Err("no XUIZ pack found".into());
    }
    Ok(())
}

/// -> (strings, ids when the table carries them).
pub fn parse_xus(b: &[u8]) -> Result<Vec<(String, Option<u16>)>, String> {
    if b.get(..4) != Some(b"XUIS") {
        return Err("not an XUIS string table".into());
    }
    let count = be16(b, 10).ok_or("short")? as usize;
    for trailer in [0usize, 4] {
        let mut pos = 12;
        let mut out = Vec::new();
        let mut ok = true;
        for _ in 0..count {
            let Some(end) = b[pos.min(b.len())..].iter().position(|&c| c == 0).map(|e| pos + e) else {
                ok = false;
                break;
            };
            let s = String::from_utf8_lossy(&b[pos..end]).into_owned();
            pos = end + 1;
            let id = if trailer == 4 {
                let Some(id) = be16(b, pos + 2) else {
                    ok = false;
                    break;
                };
                pos += 4;
                Some(id)
            } else {
                None
            };
            out.push((s, id));
        }
        if ok && pos == b.len() {
            return Ok(out);
        }
    }
    Err("the string table reads neither way to its end".into())
}

pub fn print_xus(file: &Path) -> Result<(), String> {
    let b = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    for (i, (s, id)) in parse_xus(&b)?.into_iter().enumerate() {
        match id {
            Some(id) => println!("{id}\t{}", s.replace('\n', "\\n")),
            None => println!("{i}\t{}", s.replace('\n', "\\n")),
        }
    }
    Ok(())
}
