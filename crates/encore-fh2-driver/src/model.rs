//! FH2 (Grub 1.0) modelbins: skeleton, buffers, layouts and meshes parsed into fields that write back byte for
//! byte, and a mesh's geometry (positions, normals, TEXCOORD0, skin weights) read through its vertex layout. A port
//! of avd/fh2model.go and the geometry half of avd/geo.go (both from FH2-BodyTypeTwo's gotool, the layouts of its
//! port/model.py and port/geometry.py), plus closestOnTri (Ericson, Real-Time Collision Detection 5.1.5).

use std::collections::HashMap;

use crate::grub::{Blob, Bundle};
use crate::math::{M4, V3, f16, mul4};

#[derive(Clone, Debug)]
pub struct Bone {
    pub name: String,
    pub parent: i16,
    pub first_child: i16,
    pub next: i16,
    /// Local to parent, row-major, translation in the last row.
    pub m: [f32; 16],
}

#[derive(Clone, Debug, Default)]
pub struct Buf {
    pub count: u32,
    pub stride: u16,
    pub elements: u8,
    pub pad: u8,
    pub dxgi: i32,
    pub data: Vec<u8>,
}

impl Buf {
    fn parse(d: &[u8], tag: &str) -> Result<Buf, String> {
        if d.len() < 16 {
            return Err(format!("{tag}: short buffer"));
        }
        let u32a = |o: usize| u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]]);
        let b = Buf {
            count: u32a(0),
            stride: u16::from_le_bytes([d[8], d[9]]),
            elements: d[10],
            pad: d[11],
            dxgi: u32a(12) as i32,
            data: d[16..].to_vec(),
        };
        let total = u32a(4);
        let n = b.count as usize * b.stride as usize;
        if 16 + n != d.len() || total as usize != n {
            return Err(format!("{tag}: unexpected buffer layout"));
        }
        Ok(b)
    }

    pub fn new(stride: u16, elements: u8, dxgi: i32, data: Vec<u8>) -> Buf {
        Buf {
            count: 0,
            stride,
            elements,
            pad: 0,
            dxgi,
            data,
        }
    }

    pub fn bytes(&self) -> Vec<u8> {
        let count = (self.data.len() / self.stride as usize) as u32;
        let mut w = Vec::with_capacity(16 + self.data.len());
        w.extend_from_slice(&count.to_le_bytes());
        w.extend_from_slice(&(count * self.stride as u32).to_le_bytes());
        w.extend_from_slice(&self.stride.to_le_bytes());
        w.push(self.elements);
        w.push(self.pad);
        w.extend_from_slice(&(self.dxgi as u32).to_le_bytes());
        w.extend_from_slice(&self.data);
        w
    }
}

#[derive(Clone, Debug)]
pub struct El {
    pub sem: i16,
    pub idx: i16,
    pub slot: i32,
    pub fmt: i32,
    pub offset: i32,
    pub step: i32,
}

#[derive(Clone, Debug)]
pub struct VLayout {
    pub names: Vec<String>,
    pub els: Vec<El>,
    pub packed: Vec<i32>,
    pub flags: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct FMesh {
    pub name: String,
    pub material: i16,
    pub unk2: i16,
    pub lod_mask: u16,
    pub lod_min: i8,
    pub lod_max: i8,
    pub flags: u8,
    pub b9: u8,
    pub b10: u8,
    pub influences: u8,
    pub pad: [u8; 13],
    pub face_start: u32,
    pub base_vertex: i32,
    pub index_count: u32,
    pub tri_count: u32,
    pub unk_f: f32,
    pub num_verts: u32,
    pub vlay: u32,
    /// Buffer id, slot, stride, offset.
    pub streams: Vec<[i32; 4]>,
    pub morph: i32,
    pub skin: i32,
    pub bones: Vec<i32>,
    pub v1: u32,
    pub uv: [f32; 20],
    pub v8: bool,
    pub pos_scale: [f32; 4],
    pub pos_off: [f32; 4],
}

struct Rd<'a> {
    d: &'a [u8],
    o: usize,
}

impl Rd<'_> {
    fn need(&self, n: usize) -> Result<(), String> {
        if self.o + n > self.d.len() {
            Err("modelbin blob truncated".into())
        } else {
            Ok(())
        }
    }
    fn u8(&mut self) -> Result<u8, String> {
        self.need(1)?;
        self.o += 1;
        Ok(self.d[self.o - 1])
    }
    fn u16(&mut self) -> Result<u16, String> {
        self.need(2)?;
        self.o += 2;
        Ok(u16::from_le_bytes([self.d[self.o - 2], self.d[self.o - 1]]))
    }
    fn u32(&mut self) -> Result<u32, String> {
        self.need(4)?;
        let o = self.o;
        self.o += 4;
        Ok(u32::from_le_bytes([self.d[o], self.d[o + 1], self.d[o + 2], self.d[o + 3]]))
    }
    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_bits(self.u32()?))
    }
    fn str(&mut self) -> Result<String, String> {
        let n = self.u32()? as usize;
        self.need(n)?;
        let s = String::from_utf8_lossy(&self.d[self.o..self.o + n]).into_owned();
        self.o += n;
        Ok(s)
    }
}

pub struct EModel {
    pub bundle: Bundle,
    pub bones: Vec<Bone>,
    pub vb: HashMap<i32, Buf>,
    pub skins: HashMap<i32, Buf>,
    pub ib: Option<Buf>,
    pub layouts: Vec<VLayout>,
    pub meshes: Vec<FMesh>,
}

impl EModel {
    pub fn load(raw: &[u8]) -> Result<EModel, String> {
        let bundle = Bundle::parse(raw)?;
        let mut e = EModel {
            bones: Vec::new(),
            vb: HashMap::new(),
            skins: HashMap::new(),
            ib: None,
            layouts: Vec::new(),
            meshes: Vec::new(),
            bundle: Bundle {
                major: 0,
                minor: 0,
                blobs: Vec::new(),
                align: 0,
            },
        };
        for bl in &bundle.blobs {
            match bl.tag.as_str() {
                "Skel" => e.bones = parse_skel(&bl.data)?,
                "VerB" | "Skin" | "IndB" => {
                    let b = Buf::parse(&bl.data, &bl.tag)?;
                    let id = bl.ident().unwrap_or(0);
                    match bl.tag.as_str() {
                        "VerB" => {
                            e.vb.insert(id, b);
                        }
                        "Skin" => {
                            e.skins.insert(id, b);
                        }
                        _ => e.ib = Some(b),
                    }
                }
                "VLay" => {
                    let mut r = Rd { d: &bl.data, o: 0 };
                    let n = r.u16()? as usize;
                    let mut l = VLayout {
                        names: Vec::new(),
                        els: Vec::new(),
                        packed: Vec::new(),
                        flags: None,
                    };
                    for _ in 0..n {
                        l.names.push(r.str()?);
                    }
                    let n = r.u16()? as usize;
                    for _ in 0..n {
                        l.els.push(El {
                            sem: r.u16()? as i16,
                            idx: r.u16()? as i16,
                            slot: r.u32()? as i32,
                            fmt: r.u32()? as i32,
                            offset: r.u32()? as i32,
                            step: r.u32()? as i32,
                        });
                    }
                    for _ in 0..n {
                        l.packed.push(r.u32()? as i32);
                    }
                    if bl.at_least(1, 1) {
                        l.flags = Some(r.u32()?);
                    }
                    if r.o != bl.data.len() {
                        return Err("VLay: trailing bytes".into());
                    }
                    e.layouts.push(l);
                }
                "Mesh" => e.meshes.push(parse_mesh(bl)?),
                _ => {}
            }
        }
        e.bundle = bundle;
        Ok(e)
    }

    /// Bind pose world matrices (world = local @ parent world).
    pub fn bind_world(&self) -> Vec<M4> {
        let mut out: Vec<M4> = Vec::with_capacity(self.bones.len());
        for b in &self.bones {
            let mut l = [0.0; 16];
            for k in 0..16 {
                l[k] = b.m[k] as f64;
            }
            if b.parent >= 0 {
                l = mul4(&l, &out[b.parent as usize]);
            }
            out.push(l);
        }
        out
    }

    fn indices(&self, m: &FMesh) -> Vec<u32> {
        let Some(ib) = &self.ib else { return Vec::new() };
        (0..m.index_count as usize)
            .map(|i| {
                let k = m.face_start as usize + i;
                if ib.stride == 2 {
                    u16::from_le_bytes([ib.data[2 * k], ib.data[2 * k + 1]]) as u32
                } else {
                    u32::from_le_bytes([ib.data[4 * k], ib.data[4 * k + 1], ib.data[4 * k + 2], ib.data[4 * k + 3]])
                }
            })
            .collect()
    }

    pub fn geo(&self, m: &FMesh) -> Result<Geo, String> {
        let idx = self.indices(m);
        let mut used: HashMap<u32, i32> = HashMap::new();
        let mut order = Vec::new();
        for &v in &idx {
            if let std::collections::hash_map::Entry::Vacant(e) = used.entry(v) {
                e.insert(order.len() as i32);
                order.push(v);
            }
        }
        let mut g = Geo::default();
        let mut i = 0;
        while i + 2 < idx.len() {
            g.tris.push([used[&idx[i]], used[&idx[i + 1]], used[&idx[i + 2]]]);
            i += 3;
        }
        let lay = self
            .layouts
            .get(m.vlay as usize)
            .ok_or_else(|| format!("{}: no layout {}", m.name, m.vlay))?;
        for s in &m.streams {
            let buf = self.vb.get(&s[0]).ok_or_else(|| format!("{}: no buffer {}", m.name, s[0]))?;
            let rows: Vec<usize> = order
                .iter()
                .map(|&v| (v as i64 + m.base_vertex as i64 + (s[3] / s[2]) as i64) as usize)
                .collect();
            let mut pos = 0usize;
            let stride = buf.stride as usize;
            let at = |r: usize, p: usize| -> Result<&[u8], String> {
                buf.data
                    .get(r * stride + p..)
                    .ok_or_else(|| format!("{}: vertex past its buffer", m.name))
            };
            for el in &lay.els {
                if el.slot != s[1] {
                    continue;
                }
                let name = lay.names.get(el.sem as usize).map(|s| s.as_str()).unwrap_or("");
                if name == "POSITION" && el.idx == 0 {
                    if el.fmt != 6 {
                        return Err(format!("{}: position format {}", m.name, el.fmt));
                    }
                    g.pos_row = rows.clone();
                    for &r in &rows {
                        let d = at(r, pos)?;
                        let f = |o: usize| f32::from_bits(u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])) as f64;
                        g.p.push(V3::new(f(0), f(4), f(8)));
                    }
                }
                if name == "TEXCOORD" && el.idx == 0 && matches!(el.fmt, 35 | 34 | 37) {
                    let (ou, su, ov, sv) = (m.uv[0] as f64, m.uv[1] as f64, m.uv[2] as f64, m.uv[3] as f64);
                    for &r in &rows {
                        let d = at(r, pos)?;
                        let (a, b) = (u16::from_le_bytes([d[0], d[1]]), u16::from_le_bytes([d[2], d[3]]));
                        let (u, v) = match el.fmt {
                            35 => (a as f64 / 65535.0, b as f64 / 65535.0),
                            37 => ((a as i16 as f64 / 32767.0).max(-1.0), (b as i16 as f64 / 32767.0).max(-1.0)),
                            _ => (f16(a), f16(b)),
                        };
                        g.uv.push([u * su + ou, v * sv + ov]);
                    }
                }
                if name == "NORMAL" && el.idx == 0 {
                    if el.fmt != 10 {
                        return Err(format!("{}: normal format {}", m.name, el.fmt));
                    }
                    g.attr_row = rows.clone();
                    for &r in &rows {
                        let d = at(r, pos)?;
                        let h = |o: usize| f16(u16::from_le_bytes([d[o], d[o + 1]]));
                        g.n.push(V3::new(h(0), h(2), h(4)).norm());
                    }
                }
                pos += fmt_size(el.fmt);
            }
        }
        if let Some(sk) = self.skins.get(&m.skin) {
            if !g.attr_row.is_empty() {
                let k = sk.elements as usize;
                for &r in &g.attr_row {
                    let d = sk.data.get(r * sk.stride as usize..).ok_or("skin row past its buffer")?;
                    let mut j = vec![0usize; k];
                    let mut w = vec![0f64; k];
                    for i in 0..k {
                        w[i] = f16(u16::from_le_bytes([d[4 * i], d[4 * i + 1]]));
                        j[i] = f16(u16::from_le_bytes([d[4 * i + 2], d[4 * i + 3]])).round() as usize;
                    }
                    g.j.push(j);
                    g.w.push(w);
                }
            }
        }
        Ok(g)
    }
}

fn fmt_size(f: i32) -> usize {
    match f {
        6 => 12,
        10 | 13 | 16 | 11 => 8,
        24 | 28 | 34 | 35 | 37 | 41 => 4,
        2 => 16,
        _ => 0,
    }
}

pub fn parse_skel(d: &[u8]) -> Result<Vec<Bone>, String> {
    let mut r = Rd { d, o: 0 };
    let n = r.u16()? as usize;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let name = r.str()?;
        let (parent, first_child, next) = (r.u16()? as i16, r.u16()? as i16, r.u16()? as i16);
        let mut m = [0f32; 16];
        for v in m.iter_mut() {
            *v = r.f32()?;
        }
        out.push(Bone {
            name,
            parent,
            first_child,
            next,
            m,
        });
    }
    Ok(out)
}

fn parse_mesh(bl: &Blob) -> Result<FMesh, String> {
    if bl.at_least(1, 10) {
        return Err(format!("Mesh {}.{}: not an FH2 layout", bl.major, bl.minor));
    }
    let mut r = Rd { d: &bl.data, o: 0 };
    let mut m = FMesh {
        name: bl.name(),
        ..Default::default()
    };
    m.material = r.u16()? as i16;
    m.unk2 = r.u16()? as i16;
    m.lod_mask = r.u16()?;
    m.lod_min = r.u8()? as i8;
    m.lod_max = r.u8()? as i8;
    m.flags = r.u8()?;
    m.b9 = r.u8()?;
    m.b10 = r.u8()?;
    m.influences = r.u8()?;
    r.need(13)?;
    m.pad.copy_from_slice(&r.d[r.o..r.o + 13]);
    r.o += 13;
    m.face_start = r.u32()?;
    m.base_vertex = r.u32()? as i32;
    m.index_count = r.u32()?;
    m.tri_count = r.u32()?;
    m.unk_f = r.f32()?;
    m.num_verts = r.u32()?;
    m.vlay = r.u32()?;
    let n = r.u32()? as i32;
    for _ in 0..n.max(0) {
        m.streams.push([r.u32()? as i32, r.u32()? as i32, r.u32()? as i32, r.u32()? as i32]);
    }
    m.morph = r.u32()? as i32;
    m.skin = r.u32()? as i32;
    let n = r.u32()? as i32;
    for _ in 0..n.max(0) {
        m.bones.push(r.u32()? as i32);
    }
    m.v1 = r.u32()?;
    for v in m.uv.iter_mut() {
        *v = r.f32()?;
    }
    if bl.at_least(1, 8) {
        m.v8 = true;
        for v in m.pos_scale.iter_mut() {
            *v = r.f32()?;
        }
        for v in m.pos_off.iter_mut() {
            *v = r.f32()?;
        }
    }
    if r.o != bl.data.len() {
        return Err(format!("Mesh {}: {} bytes left", m.name, bl.data.len() - r.o));
    }
    Ok(m)
}

impl FMesh {
    pub fn bytes(&self) -> Vec<u8> {
        let mut w = Vec::new();
        let u16w = |w: &mut Vec<u8>, v: u16| w.extend_from_slice(&v.to_le_bytes());
        let u32w = |w: &mut Vec<u8>, v: u32| w.extend_from_slice(&v.to_le_bytes());
        u16w(&mut w, self.material as u16);
        u16w(&mut w, self.unk2 as u16);
        u16w(&mut w, self.lod_mask);
        w.push(self.lod_min as u8);
        w.push(self.lod_max as u8);
        w.push(self.flags);
        w.push(self.b9);
        w.push(self.b10);
        w.push(self.influences);
        w.extend_from_slice(&self.pad);
        u32w(&mut w, self.face_start);
        u32w(&mut w, self.base_vertex as u32);
        u32w(&mut w, self.index_count);
        u32w(&mut w, self.tri_count);
        u32w(&mut w, self.unk_f.to_bits());
        u32w(&mut w, self.num_verts);
        u32w(&mut w, self.vlay);
        u32w(&mut w, self.streams.len() as u32);
        for s in &self.streams {
            for v in s {
                u32w(&mut w, *v as u32);
            }
        }
        u32w(&mut w, self.morph as u32);
        u32w(&mut w, self.skin as u32);
        u32w(&mut w, self.bones.len() as u32);
        for b in &self.bones {
            u32w(&mut w, *b as u32);
        }
        u32w(&mut w, self.v1);
        for v in &self.uv {
            u32w(&mut w, v.to_bits());
        }
        if self.v8 {
            for v in self.pos_scale.iter().chain(&self.pos_off) {
                u32w(&mut w, v.to_bits());
            }
        }
        w
    }
}

/// A mesh's geometry: per local vertex (first-use order of its indices) its rows, position, normal, TEXCOORD0
/// (with the mesh's UV transform) and skin.
#[derive(Clone, Debug, Default)]
pub struct Geo {
    pub pos_row: Vec<usize>,
    pub attr_row: Vec<usize>,
    pub p: Vec<V3>,
    pub n: Vec<V3>,
    pub uv: Vec<[f64; 2]>,
    pub j: Vec<Vec<usize>>,
    pub w: Vec<Vec<f64>>,
    pub tris: Vec<[i32; 3]>,
}

/// The closest point to p on triangle abc and its barycentric weights.
pub fn closest_on_tri(p: V3, a: V3, b: V3, c: V3) -> (V3, [f64; 3]) {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, [1.0, 0.0, 0.0]);
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return (b, [0.0, 1.0, 0.0]);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return (a + ab * v, [1.0 - v, v, 0.0]);
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return (c, [0.0, 0.0, 1.0]);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (a + ac * w, [1.0 - w, 0.0, w]);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (b + (c - b) * w, [0.0, 1.0 - w, w]);
    }
    let den = 1.0 / (va + vb + vc);
    let (v, w) = (vb * den, vc * den);
    (a + ab * v + ac * w, [1.0 - v - w, v, w])
}
