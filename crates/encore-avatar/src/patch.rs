//! STRB block 4: a patch for another asset's mesh (head morphs for nose / chin / ears, and the hiding templates
//! clothes link to). As XAM 2.0.17559 reads it (0x81966138 -> 0x81975d10 header, 0x81975d80 -> 0x8197a078 index
//! part, 0x8197a710 vertex part); the block is raw (not LZX), bit-packed least significant bit first.
//!
//! Index part, 0x20 bytes then data:
//!   0x00 32 entry count        0x20 32 the target mesh's index bytes (must match)
//!   0x40 128 target asset id   0xC0 32 base               0xE0 32 width
//!   then `count` values of `width` bits (+ base): triangles of the target to drop.
//! Vertex part, 0x53 bytes then records (starting at bit 0x292):
//!   0x00 32 record count       0x20 32 the target mesh's vertex bytes (must match)
//!   0x40 128 target asset id   0xC0 32 index base         0xE0 32 index width
//!   0x100 the same quantization header as mesh vertices (scale, offset, xyz widths, field base/width pairs)
//!   record: vertex index, position, the four packed fields; it replaces that vertex of the target
//!   (indices count across the target's sub-meshes; texture coordinates are kept).

use crate::mesh::Bits;

#[derive(Clone)]
pub struct Patch {
    pub target: [u8; 16],
    pub target_index_bytes: u32,
    pub dropped: Vec<u32>,
    pub target_vertex_bytes: u32,
    pub vertices: Vec<(u32, [f32; 3], [u32; 4])>,
}

fn guid(b: &Bits, bit: usize) -> [u8; 16] {
    // Stored as the 360 keeps a GUID in little-endian words: u32, u16, u16, then 8 bytes.
    let d1 = b.get(bit, 32) as u32;
    let d2 = b.get(bit + 32, 16) as u16;
    let d3 = b.get(bit + 48, 16) as u16;
    let mut g = [0u8; 16];
    g[0..4].copy_from_slice(&d1.to_be_bytes());
    g[4..6].copy_from_slice(&d2.to_be_bytes());
    g[6..8].copy_from_slice(&d3.to_be_bytes());
    for k in 0..8 {
        g[8 + k] = b.get(bit + 64 + 8 * k, 8) as u8;
    }
    g
}

pub fn parse(d: &[u8]) -> Result<Patch, String> {
    let b = Bits::new(d);
    let count = b.get(0, 32) as usize;
    let target_index_bytes = b.get(0x20, 32) as u32;
    let target = guid(&b, 0x40);
    let base = b.get(0xc0, 32) as u32;
    let width = b.get(0xe0, 32) as usize;
    if width > 32 || count * width > d.len() * 8 {
        return Err(format!("index part: {count} x {width} bits does not fit"));
    }
    let dropped: Vec<u32> = (0..count).map(|i| b.get(0x100 + i * width, width) as u32 + base).collect();
    let at = 0x20 + (count * width).div_ceil(8);
    let v = Bits::new(d.get(at..).ok_or("vertex part past the end")?);
    let n = v.get(0, 32) as usize;
    let target_vertex_bytes = v.get(0x20, 32) as u32;
    let ibase = v.get(0xc0, 32) as u32;
    let iw = v.get(0xe0, 32) as usize;
    let q = 0x100;
    let f = |bit: usize| f32::from_bits(v.get(bit, 32) as u32);
    let scale = f(q);
    let (ox, oy, oz) = (f(q + 0x20), f(q + 0x40), f(q + 0x60));
    let (wx, wy, wz) = (v.get(q + 0x80, 6) as usize, v.get(q + 0x86, 6) as usize, v.get(q + 0x8c, 6) as usize);
    let ws = [
        (v.get(q + 0xb2, 32) as usize, v.get(q + 0x92, 32) as u32),
        (v.get(q + 0xf2, 32) as usize, v.get(q + 0xd2, 32) as u32),
        (v.get(q + 0x132, 32) as usize, v.get(q + 0x112, 32) as u32),
        (v.get(q + 0x172, 32) as usize, v.get(q + 0x152, 32) as u32),
    ];
    if iw > 32 || wx > 32 || wy > 32 || wz > 32 || ws.iter().any(|w| w.0 > 32) {
        return Err("vertex part: field widths out of range".into());
    }
    let (sx, sy, sz) = (scale * 2.0, scale * 2.0 * (6f32).sqrt() / 3.0, scale * (3f32).sqrt());
    let per = iw + wx + wy + wz + ws.iter().map(|w| w.0).sum::<usize>();
    let mut p = q + 0x192;
    let mut vertices = Vec::with_capacity(n);
    for _ in 0..n {
        let idx = v.get(p, iw) as u32 + ibase;
        let r = p + iw;
        let qx = v.get(r, wx) as u32;
        let qy = v.get(r + wx, wy) as u32;
        let qz = v.get(r + wx + wy, wz) as u32;
        let y = sy * qy as f32 + oy;
        let mut z = qz as f32 * sz + oz;
        if qy & 1 != 0 {
            z += sz / 3.0;
        }
        let mut x = qx as f32 * sx + ox;
        if (qz ^ qy) & 1 != 0 {
            x += sx * 0.5;
        }
        let mut fp = r + wx + wy + wz;
        let mut fv = [0u32; 4];
        for (k, w) in ws.iter().enumerate() {
            fv[k] = (v.get(fp, w.0) as u32).wrapping_add(w.1);
            fp += w.0;
        }
        vertices.push((idx, [x, y, z], fv));
        p += per;
    }
    if p.div_ceil(8) > d.len() - at {
        return Err(format!("vertex part: {n} records of {per} bits run past the block"));
    }
    Ok(Patch {
        target,
        target_index_bytes,
        dropped,
        target_vertex_bytes,
        vertices,
    })
}
