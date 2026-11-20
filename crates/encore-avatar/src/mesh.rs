//! Avatar mesh blocks (STRB block type 3, after LZX unpacking), as XAM 2.0.17559 reads them.
//!
//! From the code (addresses in xam.xex, image base 0x815F0000):
//!   0x81974a90  mesh header: 0x30 bytes, twelve little-endian u32
//!               [0] CPU bytes  [1] GPU bytes  [2] GPU texture bytes  [3] vertex bytes  [4] index bytes
//!               [5] sub-mesh count  [6] texture count  [7] vertex region offset  [8] index region offset
//!               [9] sub-mesh records offset (CPU)  [10] texture records offset (CPU)  [11] limit
//!   0x819747d8  sub-mesh: 0x21 bytes of bitfields (id 32, elements 5, triangles 32, vertices 32,
//!               vertex type 32, stride 32, (?) 32, vertex offset 32, index offset 32), then
//!               `elements` vertex elements of 0x18 bytes (0x81971408), the vertices, the indices.
//!   0x819736a8  vertex type 3 (stride 0x28): a 434-bit header (0x819721f8: count 32; position scale f32,
//!               offset xyz f32, bit widths xyz 6 each; four (width, base) pairs for the u32 fields at
//!               +0x0C/+0x10/+0x14/+0x18), then per vertex: x y z, the four fields (value = bits + base),
//!               then six raw 16-bit values (+0x1C..+0x26).
//!   0x81970fa0  positions sit on a hexagonal close-packed lattice:
//!               y = qy*sy + oy; z = qz*sz + oz (+ sz/3 when qy is odd); x = qx*sx + ox (+ sx/2 when qy^qz is odd)
//!               with (sx, sy, sz) = scale * (2, 2*sqrt(6)/3, sqrt(3))  (initializer 0x81a70f50)
//!   0x81971658  indices: 8-byte header (count 32, base 16 at +6, width 16 at +4), then count values of
//!               `width` bits, index = value + base.
//! Bits are taken least significant first from little-endian words, i.e. LSB-first through the bytes.

pub struct Bits<'a> {
    d: &'a [u8],
}

impl<'a> Bits<'a> {
    pub fn new(d: &'a [u8]) -> Self {
        Bits { d }
    }
    pub fn get(&self, bit: usize, n: usize) -> u64 {
        let mut v = 0u64;
        for i in 0..n {
            let b = bit + i;
            let byte = self.d.get(b / 8).copied().unwrap_or(0);
            v |= (((byte >> (b % 8)) & 1) as u64) << i;
        }
        v
    }
}

fn le32(d: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}

#[derive(Debug, Clone)]
pub struct SubMesh {
    pub id: u32,
    pub triangles: u32,
    pub vertices: u32,
    pub vtype: u32,
    pub stride: u32,
    pub unknown: u32,
    pub voff: u32,
    pub ioff: u32,
    pub elements: Vec<[u8; 0x18]>,
    pub pos: Vec<[f32; 3]>,
    pub fields: Vec<[u32; 4]>,
    pub raw16: Vec<Vec<u16>>,
    pub idx: Vec<u32>,
}

pub struct Mesh {
    pub header: [u32; 12],
    pub subs: Vec<SubMesh>,
    /// Byte offset where the texture records start (after the last sub-mesh).
    pub textures_at: usize,
}

fn vertices(d: &[u8], at: usize, n: usize, vtype: u32) -> Result<(Vec<[f32; 3]>, Vec<[u32; 4]>, Vec<Vec<u16>>, usize), String> {
    let n16 = 2 * vtype as usize;
    let b = Bits::new(&d[at..]);
    let count = b.get(0, 32) as usize;
    if count != n {
        return Err(format!("vertex header says {count} vertices, the sub-mesh {n}"));
    }
    let f = |bit: usize| f32::from_bits(b.get(bit, 32) as u32);
    let scale = f(0x20);
    let (ox, oy, oz) = (f(0x40), f(0x60), f(0x80));
    let (wx, wy, wz) = (b.get(0xa0, 6) as usize, b.get(0xa6, 6) as usize, b.get(0xac, 6) as usize);
    // (width, base) of the fields written to +0x0C, +0x10, +0x14, +0x18.
    // Each base comes first, its width 32 bits later (0x8197a630, 0x8197a4d8, 0x819721f8).
    let w0 = (b.get(0xd2, 32) as usize, b.get(0xb2, 32) as u32);
    let w1 = (b.get(0x112, 32) as usize, b.get(0xf2, 32) as u32);
    let w2 = (b.get(0x152, 32) as usize, b.get(0x132, 32) as u32);
    let w3 = (b.get(0x192, 32) as usize, b.get(0x172, 32) as u32);
    let ws = [w0, w1, w2, w3];
    let (sx, sy, sz) = (scale * 2.0, scale * 2.0 * (6f32).sqrt() / 3.0, scale * (3f32).sqrt());
    // Type N carries 2N raw 16-bit values after the fields (types 1..6: 0x81972b28, 0x819730b0, 0x819736a8,
    // 0x81973d60, 0x819741e8, 0x81974670; strides 0x1C + 4N). Type 7 has its own path (0x819746e8).
    if !(1..=6).contains(&vtype) {
        return Err(format!("vertex type {vtype} is not decoded yet"));
    }
    let per = wx + wy + wz + ws.iter().map(|w| w.0).sum::<usize>() + 16 * n16;
    let mut p = 0x1b2;
    let (mut pos, mut fields, mut raw) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
    for _ in 0..n {
        let qx = b.get(p, wx) as u32;
        let qy = b.get(p + wx, wy) as u32;
        let qz = b.get(p + wx + wy, wz) as u32;
        let y = sy * qy as f32 + oy;
        let mut z = qz as f32 * sz + oz;
        if qy & 1 != 0 {
            z += sz / 3.0;
        }
        let mut x = qx as f32 * sx + ox;
        if (qz ^ qy) & 1 != 0 {
            x += sx * 0.5;
        }
        pos.push([x, y, z]);
        let mut q = p + wx + wy + wz;
        let mut fv = [0u32; 4];
        for (k, w) in ws.iter().enumerate() {
            fv[k] = (b.get(q, w.0) as u32).wrapping_add(w.1);
            q += w.0;
        }
        fields.push(fv);
        raw.push((0..n16).map(|k| b.get(q + 16 * k, 16) as u16).collect());
        p += per;
    }
    let bytes = (n * per + 0x1b9) >> 3;
    Ok((pos, fields, raw, at + bytes))
}

fn indices(d: &[u8], at: usize, n: usize) -> Result<(Vec<u32>, usize), String> {
    let b = Bits::new(&d[at..]);
    let count = b.get(0, 32) as usize;
    let width = b.get(48, 16) as usize;
    let base = b.get(32, 16) as u32;
    if count < n {
        return Err(format!("index header has {count} indices, the sub-mesh needs {n}"));
    }
    let v = (0..n).map(|i| b.get(64 + i * width, width) as u32 + base).collect();
    Ok((v, at + ((count * width + 0x47) >> 3)))
}

pub fn parse(d: &[u8]) -> Result<Mesh, String> {
    if d.len() < 0x30 {
        return Err("mesh block shorter than its header".into());
    }
    let mut header = [0u32; 12];
    for (i, h) in header.iter_mut().enumerate() {
        *h = le32(d, 4 * i);
    }
    let mut at = 0x30;
    let mut subs = Vec::new();
    for _ in 0..header[5] {
        let b = Bits::new(&d[at..at + 0x21]);
        let mut s = SubMesh {
            id: b.get(0, 32) as u32,
            triangles: b.get(0x25, 32) as u32,
            vertices: b.get(0x45, 32) as u32,
            vtype: b.get(0x65, 32) as u32,
            stride: b.get(0x85, 32) as u32,
            unknown: b.get(0xa5, 32) as u32,
            voff: b.get(0xc5, 32) as u32,
            ioff: b.get(0xe5, 32) as u32,
            elements: Vec::new(),
            pos: Vec::new(),
            fields: Vec::new(),
            raw16: Vec::new(),
            idx: Vec::new(),
        };
        let ne = b.get(0x20, 5) as usize;
        at += 0x21;
        for _ in 0..ne {
            let mut e = [0u8; 0x18];
            e.copy_from_slice(&d[at..at + 0x18]);
            s.elements.push(e);
            at += 0x18;
        }
        if s.stride != 0x1c + 4 * s.vtype {
            return Err(format!("vertex type {} with stride {} breaks the 0x1C + 4N rule", s.vtype, s.stride));
        }
        let (p, f, r, next) = vertices(d, at, s.vertices as usize, s.vtype)?;
        s.pos = p;
        s.fields = f;
        s.raw16 = r;
        at = next;
        let (ix, next) = indices(d, at, s.triangles as usize * 3)?;
        s.idx = ix;
        at = next;
        subs.push(s);
    }
    Ok(Mesh {
        header,
        subs,
        textures_at: at,
    })
}

/// Wavefront OBJ of every sub-mesh (positions and faces only).
pub fn obj(m: &Mesh) -> String {
    let mut s = String::new();
    let mut base = 1;
    for (i, sm) in m.subs.iter().enumerate() {
        s.push_str(&format!("o sub{i}\n"));
        for p in &sm.pos {
            s.push_str(&format!("v {} {} {}\n", p[0], p[1], p[2]));
        }
        for t in sm.idx.chunks(3) {
            if t.len() == 3 {
                s.push_str(&format!("f {} {} {}\n", t[0] + base, t[1] + base, t[2] + base));
            }
        }
        base += sm.pos.len() as u32;
    }
    s
}
