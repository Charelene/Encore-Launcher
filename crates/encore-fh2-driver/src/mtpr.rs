//! Material parameter blocks (MTPR): u8 count, entries of u16 format (2 FH2, 3 FH3 with a 16-byte guid), u32 name
//! hash (crc32 of the parameter name), u8 type, value: 0/1 float4, 2 float, 11 float2, 6 texture (varint length,
//! path, u32 crc32 of the lower-case path), 7 sampler state (12 bytes). A port of avd/mtpr.go (from
//! FH2-BodyTypeTwo's gotool/mtpr.go; SerializeParams is its port/mtpr.py's serialize).

#[derive(Clone, Debug)]
pub struct Param {
    pub name: u32,
    pub typ: u8,
    pub vals: Vec<f32>,
    pub path: String,
    /// Type 7: the sampler state as stored.
    pub raw: Vec<u8>,
}

fn varint(d: &[u8], mut o: usize) -> Result<(usize, usize), String> {
    let (mut v, mut shift) = (0usize, 0u32);
    loop {
        let b = *d.get(o).ok_or("MTPR truncated")?;
        o += 1;
        v |= ((b & 0x7f) as usize) << shift;
        shift += 7;
        if b & 0x80 == 0 {
            return Ok((v, o));
        }
    }
}

fn put_varint(mut n: usize) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let b = (n & 0x7f) as u8;
        n >>= 7;
        if n != 0 {
            out.push(b | 0x80);
            continue;
        }
        out.push(b);
        return out;
    }
}

/// The parameters in their stored order.
pub fn parse(d: &[u8]) -> Result<Vec<Param>, String> {
    let n = *d.first().ok_or("empty MTPR")? as usize;
    let mut o = 1;
    let mut out = Vec::with_capacity(n);
    let get = |o: usize, k: usize| d.get(o..o + k).ok_or_else(|| "MTPR truncated".to_string());
    for _ in 0..n {
        let h = get(o, 7)?;
        let fmtv = u16::from_le_bytes([h[0], h[1]]);
        let name = u32::from_le_bytes([h[2], h[3], h[4], h[5]]);
        let t = h[6];
        o += 7;
        if fmtv >= 3 {
            o += 16;
        }
        let mut p = Param {
            name,
            typ: t,
            vals: Vec::new(),
            path: String::new(),
            raw: Vec::new(),
        };
        match t {
            6 => {
                let (ln, no) = varint(d, o)?;
                o = no;
                p.path = String::from_utf8_lossy(get(o, ln)?).into_owned();
                o += ln + 4;
            }
            0 | 1 | 2 | 11 => {
                let k = match t {
                    2 => 1,
                    11 => 2,
                    _ => 4,
                };
                for _ in 0..k {
                    let b = get(o, 4)?;
                    p.vals.push(f32::from_bits(u32::from_le_bytes([b[0], b[1], b[2], b[3]])));
                    o += 4;
                }
            }
            7 => {
                p.raw = get(o, 12)?.to_vec();
                o += 12;
            }
            _ => return Err(format!("MTPR: parameter type {t}")),
        }
        out.push(p);
    }
    Ok(out)
}

/// The FH2 form (entry format 2, no guids): values first and textures after, then crc32 of each half and a zero
/// word.
pub fn serialize(ps: &[Param]) -> Vec<u8> {
    let (mut vals, mut texs) = (Vec::new(), Vec::new());
    let head = |p: &Param| {
        let mut b = Vec::with_capacity(7);
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&p.name.to_le_bytes());
        b.push(p.typ);
        b
    };
    for p in ps {
        if p.typ == 6 {
            texs.extend(head(p));
            texs.extend(put_varint(p.path.len()));
            texs.extend_from_slice(p.path.as_bytes());
            texs.extend_from_slice(&crc32fast::hash(p.path.to_lowercase().as_bytes()).to_le_bytes());
            continue;
        }
        vals.extend(head(p));
        vals.extend_from_slice(&p.raw);
        for v in &p.vals {
            vals.extend_from_slice(&v.to_bits().to_le_bytes());
        }
    }
    let mut out = vec![ps.len() as u8];
    out.extend_from_slice(&vals);
    out.extend_from_slice(&texs);
    let c = |b: &[u8]| if b.is_empty() { 0 } else { crc32fast::hash(b) };
    out.extend_from_slice(&c(&vals).to_le_bytes());
    out.extend_from_slice(&c(&texs).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out
}
