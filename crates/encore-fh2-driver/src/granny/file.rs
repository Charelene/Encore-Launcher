//! Granny 2.9 (.gr2) files as FH2 and FH3 ship them: compressed sections expanded (oodle1.rs; oodle0.rs) into the layout
//! tools/gr2unpack.c writes (header and section table, every section's data 16-byte aligned, then the fixup and
//! marshalling tables), objects read through the file's own type definitions (granny_data_type_definition, 64-bit
//! packed, 44 bytes) with the pointer fixups applied by lookup, and the in-place edits the driver files need
//! (inverse binds, a bone name, the header CRC).
//!
//! The reader is a port of avd/granny.go (itself a Go port of FH2-BodyTypeTwo's port/granny.py); the patcher of
//! avd/gr2patch.go. The CRC is CRC-32 (IEEE) from the section table to TotalSize, as stig.zip's and fd7.zip's
//! driver.gr2 carry it.

use std::collections::HashMap;
use std::sync::Mutex;

use super::{oodle0, oodle1};

const HDR: usize = 0x20;

fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn put32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}

/// Whether any section is still compressed.
pub fn is_packed(raw: &[u8]) -> bool {
    if raw.len() < HDR + 0x24 {
        return false;
    }
    let sec_off = u32le(raw, HDR + 12) as usize;
    let nsec = u32le(raw, HDR + 16) as usize;
    (0..nsec).any(|i| {
        raw.get(HDR + sec_off + 44 * i..HDR + sec_off + 44 * i + 4)
            .map(|b| u32le(b, 0) != 0)
            .unwrap_or(false)
    })
}

/// The file with every section stored uncompressed (format 0), byte for byte what tools/gr2unpack.c writes from
/// the exe's own decompressor. An uncompressed file comes back as it is.
pub fn unpack(raw: &[u8]) -> Result<Vec<u8>, String> {
    if raw.len() < HDR + 0x24 {
        return Err("not a Granny file".into());
    }
    if !is_packed(raw) {
        return Ok(raw.to_vec());
    }
    let sec_off = u32le(raw, HDR + 12) as usize;
    let nsec = u32le(raw, HDR + 16) as usize;
    let table = HDR + sec_off;
    let table_end = table + nsec * 44;
    if table_end > raw.len() {
        return Err("Granny section table past the end".into());
    }
    let mut out = raw[..table_end].to_vec();
    for i in 0..nsec {
        let s = table + i * 44;
        let (fmt, doff, dsize, exp, st0, st1) = (
            u32le(&out, s),
            u32le(&out, s + 4) as usize,
            u32le(&out, s + 8) as usize,
            u32le(&out, s + 12),
            u32le(&out, s + 20),
            u32le(&out, s + 24),
        );
        let data = if exp == 0 {
            Vec::new()
        } else {
            let src = raw.get(doff..doff + dsize).ok_or_else(|| format!("section {i} past the end"))?;
            match fmt {
                0 => {
                    let mut d = src[..src.len().min(exp as usize)].to_vec();
                    d.resize(exp as usize, 0);
                    d
                }
                1 => oodle0::decompress(src, [st0, st1, exp]).map_err(|e| format!("section {i}: {e}"))?,
                2 => oodle1::decompress(src, [st0, st1, exp]).map_err(|e| format!("section {i}: {e}"))?,
                f => return Err(format!("section {i}: Granny compression {f} not supported")),
            }
        };
        let at = (out.len() + 15) & !15;
        out.resize(at, 0);
        out.extend_from_slice(&data);
        put32(&mut out, s, 0);
        put32(&mut out, s + 4, at as u32);
        put32(&mut out, s + 8, exp);
        put32(&mut out, s + 20, exp);
        put32(&mut out, s + 24, exp);
    }
    for i in 0..nsec {
        let s = table + i * 44;
        for k in 0..2 {
            let off = u32le(&out, s + 28 + 8 * k) as usize;
            let cnt = u32le(&out, s + 32 + 8 * k) as usize;
            let at = out.len();
            out.extend_from_slice(raw.get(off..off + cnt * 12).ok_or_else(|| format!("section {i}: fixups past the end"))?);
            put32(&mut out, s + 28 + 8 * k, at as u32);
        }
    }
    let total = out.len() as u32;
    put32(&mut out, HDR + 4, total);
    Ok(out)
}

/// The file's CRC renewed (from the section table to TotalSize).
pub fn with_crc(mut raw: Vec<u8>) -> Vec<u8> {
    let total = u32le(&raw, HDR + 4) as usize;
    let start = HDR + u32le(&raw, HDR + 12) as usize;
    let c = crc32fast::hash(&raw[start..total]);
    put32(&mut raw, HDR + 8, c);
    raw.truncate(total);
    raw
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct Ref {
    pub sec: usize,
    pub off: usize,
}

#[derive(Clone, Debug)]
struct Member {
    kind: u32,
    name: String,
    typ: Option<Ref>,
    width: i32,
}

/// A decoded value: arrays of one plain scalar come back as `Floats`, other arrays as `List`.
#[derive(Clone, Debug)]
pub enum Val {
    None,
    F(f64),
    I(i64),
    Str(String),
    Obj(Box<Obj>),
    List(Vec<Val>),
    Floats(Vec<f64>),
}

/// One decoded Granny object: member names in file order.
#[derive(Clone, Debug, Default)]
pub struct Obj {
    pub names: Vec<String>,
    pub vals: Vec<Val>,
    pub at: Ref,
    pub t: Ref,
}

static NONE: Val = Val::None;

impl Obj {
    pub fn get(&self, name: &str) -> &Val {
        self.names.iter().position(|n| n == name).map(|i| &self.vals[i]).unwrap_or(&NONE)
    }
    pub fn obj(&self, name: &str) -> Option<&Obj> {
        match self.get(name) {
            Val::Obj(o) => Some(o),
            _ => None,
        }
    }
    pub fn list(&self, name: &str) -> &[Val] {
        match self.get(name) {
            Val::List(l) => l,
            _ => &[],
        }
    }
    pub fn str(&self, name: &str) -> &str {
        match self.get(name) {
            Val::Str(s) => s,
            _ => "",
        }
    }
    pub fn float(&self, name: &str) -> f64 {
        num(self.get(name))
    }
    /// The name of the first member starting with prefix (curve data headers carry their format there).
    pub fn header_name(&self, prefix: &str) -> &str {
        self.names.iter().find(|n| n.starts_with(prefix)).map(|s| s.as_str()).unwrap_or("")
    }
}

pub fn num(v: &Val) -> f64 {
    match v {
        Val::F(x) => *x,
        Val::I(x) => *x as f64,
        _ => 0.0,
    }
}

pub fn floats(v: &Val) -> Vec<f64> {
    match v {
        Val::Floats(f) => f.clone(),
        Val::List(l) => l.iter().map(num).collect(),
        _ => Vec::new(),
    }
}

pub fn as_obj(v: &Val) -> Option<&Obj> {
    match v {
        Val::Obj(o) => Some(o),
        _ => None,
    }
}

pub struct Gr2 {
    data: Vec<Vec<u8>>,
    ptr: HashMap<Ref, Ref>,
    root: [Ref; 2],
    types: Mutex<HashMap<Ref, Vec<Member>>>,
}

fn scalar_size(kind: u32) -> Option<usize> {
    match kind {
        10 => Some(4),
        11..=14 => Some(1),
        15..=18 => Some(2),
        19 | 20 => Some(4),
        21 => Some(2),
        _ => None,
    }
}

fn fixed_size(kind: u32) -> usize {
    match kind {
        2 => 8,
        3 | 4 => 12,
        5 => 16,
        7 => 20,
        8 => 8,
        9 => 68,
        22 => 8,
        _ => 0,
    }
}

pub fn f16(u: u16) -> f64 {
    f32::from_bits(crate::math::half_to_float_bits(u)) as f64
}

impl Gr2 {
    /// A Granny file (compressed or not).
    pub fn open(raw: &[u8]) -> Result<Gr2, String> {
        let raw = unpack(raw)?;
        Gr2::open_unpacked(&raw)
    }

    pub fn open_unpacked(raw: &[u8]) -> Result<Gr2, String> {
        let sec_off = u32le(raw, HDR + 12) as usize;
        let nsec = u32le(raw, HDR + 16) as usize;
        let root = [
            Ref {
                sec: u32le(raw, HDR + 0x14) as usize,
                off: u32le(raw, HDR + 0x18) as usize,
            },
            Ref {
                sec: u32le(raw, HDR + 0x1c) as usize,
                off: u32le(raw, HDR + 0x20) as usize,
            },
        ];
        let mut g = Gr2 {
            data: Vec::new(),
            ptr: HashMap::new(),
            root,
            types: Mutex::new(HashMap::new()),
        };
        for i in 0..nsec {
            let o = HDR + sec_off + i * 44;
            let f = |k: usize| u32le(raw, o + 4 * k) as usize;
            let (fmtc, doff, exp, fix_off, fix_n) = (f(0), f(1), f(3), f(7), f(8));
            if fmtc != 0 {
                return Err(format!("section {i} still compressed (format {fmtc})"));
            }
            g.data.push(raw.get(doff..doff + exp).ok_or("section past the end")?.to_vec());
            for k in 0..fix_n {
                let p = fix_off + 12 * k;
                g.ptr.insert(
                    Ref {
                        sec: i,
                        off: u32le(raw, p) as usize,
                    },
                    Ref {
                        sec: u32le(raw, p + 4) as usize,
                        off: u32le(raw, p + 8) as usize,
                    },
                );
            }
        }
        Ok(g)
    }

    fn p(&self, s: usize, o: usize) -> Option<Ref> {
        self.ptr.get(&Ref { sec: s, off: o }).copied()
    }

    fn str_at(&self, r: Option<Ref>) -> String {
        let Some(r) = r else { return String::new() };
        let d = &self.data[r.sec];
        let mut k = r.off;
        while k < d.len() && d[k] != 0 {
            k += 1;
        }
        String::from_utf8_lossy(&d[r.off..k]).into_owned()
    }

    fn members(&self, t: Ref) -> Vec<Member> {
        if let Some(m) = self.types.lock().unwrap().get(&t) {
            return m.clone();
        }
        let mut out = Vec::new();
        let d = &self.data[t.sec];
        let mut o = t.off;
        loop {
            let kind = u32le(d, o);
            if kind == 0 {
                break;
            }
            out.push(Member {
                kind,
                name: self.str_at(self.p(t.sec, o + 4)),
                typ: self.p(t.sec, o + 12),
                width: u32le(d, o + 20) as i32,
            });
            o += 44;
        }
        self.types.lock().unwrap().insert(t, out.clone());
        out
    }

    pub(crate) fn size(&self, t: Ref) -> usize {
        self.members(t).iter().map(|m| self.msize(m) * (m.width.max(1) as usize)).sum()
    }

    fn msize(&self, m: &Member) -> usize {
        if m.kind == 1 {
            return m.typ.map(|t| self.size(t)).unwrap_or(0);
        }
        let f = fixed_size(m.kind);
        if f > 0 {
            return f;
        }
        scalar_size(m.kind).unwrap_or(0)
    }

    fn scalar(kind: u32, d: &[u8]) -> Val {
        match kind {
            10 => Val::F(f32::from_bits(u32le(d, 0)) as f64),
            11 | 13 => Val::I(d[0] as i8 as i64),
            12 | 14 => Val::I(d[0] as i64),
            15 | 17 => Val::I(i16::from_le_bytes([d[0], d[1]]) as i64),
            16 | 18 => Val::I(u16::from_le_bytes([d[0], d[1]]) as i64),
            19 => Val::I(u32le(d, 0) as i32 as i64),
            20 => Val::I(u32le(d, 0) as i64),
            21 => Val::F(f16(u16::from_le_bytes([d[0], d[1]]))),
            _ => Val::None,
        }
    }

    pub fn read(&self, t: Ref, at: Option<Ref>) -> Option<Obj> {
        let at = at?;
        let (s, mut o) = (at.sec, at.off);
        let d = &self.data[s];
        let mut out = Obj { at, t, ..Default::default() };
        for m in self.members(t) {
            let n = m.width.max(1) as usize;
            let mut vals = Vec::with_capacity(n);
            for _ in 0..n {
                if m.kind == 1 {
                    let ty = m.typ.unwrap_or_default();
                    vals.push(
                        self.read(ty, Some(Ref { sec: s, off: o }))
                            .map(|x| Val::Obj(Box::new(x)))
                            .unwrap_or(Val::None),
                    );
                    o += self.size(ty);
                    continue;
                }
                if let Some(sz) = scalar_size(m.kind) {
                    vals.push(Self::scalar(m.kind, &d[o..]));
                    o += sz;
                    continue;
                }
                match m.kind {
                    2 => vals.push(match m.typ {
                        Some(ty) => self.read(ty, self.p(s, o)).map(|x| Val::Obj(Box::new(x))).unwrap_or(Val::None),
                        None => Val::None,
                    }),
                    3 => {
                        let cnt = u32le(d, o) as i32;
                        vals.push(self.array(m.typ, self.p(s, o + 4), cnt));
                    }
                    4 => {
                        let cnt = u32le(d, o) as i32;
                        let tgt = self.p(s, o + 4);
                        let mut items = Vec::new();
                        if let (Some(tgt), Some(ty)) = (tgt, m.typ) {
                            for k in 0..cnt.max(0) as usize {
                                items.push(
                                    self.read(ty, self.p(tgt.sec, tgt.off + 8 * k))
                                        .map(|x| Val::Obj(Box::new(x)))
                                        .unwrap_or(Val::None),
                                );
                            }
                        }
                        vals.push(Val::List(items));
                    }
                    5 => {
                        let (tr, ob) = (self.p(s, o), self.p(s, o + 8));
                        vals.push(match (tr, ob) {
                            (Some(tr), Some(ob)) => self.read(tr, Some(ob)).map(|x| Val::Obj(Box::new(x))).unwrap_or(Val::None),
                            _ => Val::None,
                        });
                    }
                    7 => {
                        let tr = self.p(s, o);
                        let cnt = u32le(d, o + 8) as i32;
                        vals.push(match tr {
                            Some(_) => self.array(tr, self.p(s, o + 12), cnt),
                            None => Val::List(Vec::new()),
                        });
                    }
                    8 => vals.push(Val::Str(self.str_at(self.p(s, o)))),
                    9 => {
                        let f: Vec<f64> = (0..16).map(|i| f32::from_bits(u32le(d, o + 4 + 4 * i)) as f64).collect();
                        vals.push(Val::Obj(Box::new(Obj {
                            names: ["Flags", "Position", "Orientation", "ScaleShear"].iter().map(|s| s.to_string()).collect(),
                            vals: vec![
                                Val::I(u32le(d, o) as i64),
                                Val::Floats(f[0..3].to_vec()),
                                Val::Floats(f[3..7].to_vec()),
                                Val::Floats(f[7..16].to_vec()),
                            ],
                            ..Default::default()
                        })));
                    }
                    _ => vals.push(Val::None),
                }
                o += fixed_size(m.kind);
            }
            out.names.push(m.name.clone());
            if m.width <= 0 {
                out.vals.push(vals.into_iter().next().unwrap_or(Val::None));
            } else {
                out.vals.push(Val::List(vals));
            }
        }
        Some(out)
    }

    fn array(&self, t: Option<Ref>, tgt: Option<Ref>, cnt: i32) -> Val {
        let (Some(t), Some(tgt)) = (t, tgt) else { return Val::List(Vec::new()) };
        if cnt <= 0 {
            return Val::List(Vec::new());
        }
        let cnt = cnt as usize;
        let mem = self.members(t);
        if mem.len() == 1 && mem[0].width <= 0 {
            if let Some(sz) = scalar_size(mem[0].kind) {
                let d = &self.data[tgt.sec];
                return Val::Floats((0..cnt).map(|k| num(&Self::scalar(mem[0].kind, &d[tgt.off + k * sz..]))).collect());
            }
        }
        let sz = self.size(t);
        Val::List(
            (0..cnt)
                .map(|k| {
                    self.read(
                        t,
                        Some(Ref {
                            sec: tgt.sec,
                            off: tgt.off + k * sz,
                        }),
                    )
                    .map(|x| Val::Obj(Box::new(x)))
                    .unwrap_or(Val::None)
                })
                .collect(),
        )
    }

    pub fn root(&self) -> Obj {
        self.read(self.root[0], Some(self.root[1])).unwrap_or_default()
    }

    /// The byte offset of member `name` inside an object of type t.
    pub fn field_off(&self, t: Ref, name: &str) -> Option<usize> {
        let mut o = 0;
        for m in self.members(t) {
            if m.name == name {
                return Some(o);
            }
            o += self.msize(&m) * m.width.max(1) as usize;
        }
        None
    }
}

/// Edits to an uncompressed Granny file for the game (avd/gr2patch.go).
pub struct Gr2Patch {
    raw: Vec<u8>,
    pub g: Gr2,
    sec_off: Vec<usize>,
}

impl Gr2Patch {
    pub fn new(src: &[u8]) -> Result<Gr2Patch, String> {
        let raw = unpack(src)?;
        let g = Gr2::open_unpacked(&raw)?;
        let sec_tab = u32le(&raw, HDR + 12) as usize;
        let nsec = u32le(&raw, HDR + 16) as usize;
        let sec_off = (0..nsec).map(|i| u32le(&raw, HDR + sec_tab + i * 44 + 4) as usize).collect();
        Ok(Gr2Patch { raw, g, sec_off })
    }

    /// The first skeleton's bones.
    pub fn bones(&self) -> Vec<Obj> {
        let root = self.g.root();
        root.list("Skeletons")
            .first()
            .and_then(as_obj)
            .map(|sk| sk.list("Bones").iter().filter_map(as_obj).cloned().collect())
            .unwrap_or_default()
    }

    /// A bone's InverseWorldTransform (row-major, row vectors, as Granny stores it).
    pub fn set_inverse_world(&mut self, b: &Obj, m: &[f64; 16]) -> Result<(), String> {
        let off = self.g.field_off(b.t, "InverseWorldTransform").ok_or("no member InverseWorldTransform")?;
        let at = self.sec_off[b.at.sec] + b.at.off + off;
        for (i, v) in m.iter().enumerate() {
            put32(&mut self.raw, at + 4 * i, (*v as f32).to_bits());
        }
        Ok(())
    }

    /// Every NUL-terminated string `from` in the file replaced by `to` (same length); how many it replaced.
    pub fn rename(&mut self, from: &str, to: &str) -> Result<usize, String> {
        if from.len() != to.len() {
            return Err(format!("rename {from:?} -> {to:?}: lengths differ"));
        }
        let mut want = from.as_bytes().to_vec();
        want.push(0);
        let mut n = 0;
        let mut i = 0;
        while i + want.len() <= self.raw.len() {
            let Some(k) = find(&self.raw[i..], &want) else { break };
            let at = i + k;
            if at == 0 || self.raw[at - 1] == 0 {
                self.raw[at..at + to.len()].copy_from_slice(to.as_bytes());
                n += 1;
            }
            i = at + want.len();
        }
        Ok(n)
    }

    /// The file with the CRC brought up to date.
    pub fn bytes(self) -> Vec<u8> {
        with_crc(self.raw)
    }
}

pub fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    hay.windows(needle.len()).position(|w| w == needle)
}
