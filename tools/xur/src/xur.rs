//! XUR version 8 ("XUIB"): a header, a table of sections, pools (strings, vectors, quaternions, floats, colours, figures, keyframe
//! data, named frames) and the DATA section, the element tree. An element stores its class name, a flag byte, and then per class of its
//! hierarchy a bit mask of the properties it sets, each value an index into a pool. Read as XUIHelper (XUR/V8) reads it.

use serde_json::{Value, json};

use crate::schema::{Kind, PropDef, Schema};

struct R<'a> {
    d: &'a [u8],
    p: usize,
}

impl<'a> R<'a> {
    fn u8(&mut self) -> Result<u8, String> {
        let v = *self.d.get(self.p).ok_or("read past the end")?;
        self.p += 1;
        Ok(v)
    }
    fn n<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let b = self.d.get(self.p..self.p + N).ok_or("read past the end")?;
        self.p += N;
        Ok(b.try_into().unwrap())
    }
    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_be_bytes(self.n()?))
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_be_bytes(self.n()?))
    }
    fn i32(&mut self) -> Result<i32, String> {
        Ok(i32::from_be_bytes(self.n()?))
    }
    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_be_bytes(self.n()?))
    }
    /// < 0xF0: one byte; 0xF0..=0xFE: twelve bits over two bytes; 0xFF: a u32 follows.
    fn packed(&mut self) -> Result<u32, String> {
        let a = self.u8()?;
        Ok(match a {
            0xFF => self.u32()?,
            x if x < 0xF0 => x as u32,
            x => (((x as u32) << 8) & 0xF00) | self.u8()? as u32,
        })
    }
    fn cstr(&mut self) -> Result<String, String> {
        let end = self.d[self.p..].iter().position(|&c| c == 0).ok_or("unterminated string")? + self.p;
        let s = String::from_utf8_lossy(&self.d[self.p..end]).into_owned();
        self.p = end + 1;
        Ok(s)
    }
}

#[derive(Clone, Debug)]
pub enum V {
    Bool(bool),
    Int(u32),
    Float(f32),
    Str(String),
    Colour([u8; 4]),
    Vector([f32; 3]),
    Quat([f32; 4]),
    Figure(usize),
    Compound(Vec<Prop>),
    List(Vec<V>),
}

#[derive(Clone, Debug)]
pub struct Prop {
    pub name: String,
    pub value: V,
}

#[derive(Clone, Debug, Default)]
pub struct Named {
    pub name: String,
    pub frame: u32,
    pub command: String,
    pub target: String,
}

/// (frame, interpolation, [(property, value)]). The interpolation is the key's curve as the dashboard reads its KEYD
/// record: "linear", "none" (hold), "ease(in,out,scale)" (a Bezier from three signed percentages), "c<n>" for curves
/// 3 to 9 and "c<n>(p1,p2)" for 7, 10, 11 and 12 (parameters from the VECT pool), with ".out" or ".inout" when the
/// curve runs in that direction.
pub type Key = (u32, String, Vec<(String, V)>);

#[derive(Clone, Debug, Default)]
pub struct Timeline {
    pub target: String,
    /// (frame, interpolation, [(property, value)])
    pub keys: Vec<Key>,
}

#[derive(Clone, Debug, Default)]
pub struct Element {
    pub class: String,
    pub props: Vec<Prop>,
    pub children: Vec<Element>,
    pub named: Vec<Named>,
    pub timelines: Vec<Timeline>,
}

impl Element {
    pub fn get(&self, name: &str) -> Option<&V> {
        self.props.iter().find(|p| p.name == name).map(|p| &p.value)
    }
    pub fn id(&self) -> String {
        match self.get("Id") {
            Some(V::Str(s)) => s.clone(),
            _ => String::new(),
        }
    }
}

pub struct Xur {
    pub root: Element,
}

struct Pools {
    strings: Vec<String>,
    vectors: Vec<[f32; 3]>,
    quats: Vec<[f32; 4]>,
    floats: Vec<f32>,
    colours: Vec<[u8; 4]>,
    /// (bounding box w, h, points) and each figure's byte offset in the section
    figures: Vec<(f32, f32, usize)>,
    keyp: Vec<u32>,
    /// (frame, interpolation, first property index)
    keyd: Vec<(u32, String, u32)>,
    named: Vec<Named>,
    shared: Vec<Vec<Prop>>,
    compounds: Vec<Vec<Prop>>,
}

const COMPOUND: [(&str, &str); 3] = [
    ("Fill", "XuiFigureFill"),
    ("Gradient", "XuiFigureFillGradient"),
    ("Stroke", "XuiFigureStroke"),
];

pub fn parse(d: &[u8], schema: &Schema) -> Result<Xur, String> {
    let mut r = R { d, p: 0 };
    if &r.n::<4>()? != b"XUIB" {
        return Err("not an XUIB scene".into());
    }
    let version = r.u32()?;
    if version != 8 {
        return Err(format!("version {version}, only 8 is read"));
    }
    let _flags = r.u32()?;
    let _tool = r.u16()?;
    let size = r.u32()? as usize;
    if size != d.len() {
        return Err(format!("declared size {size}, file {}", d.len()));
    }
    let sections = r.u16()?;
    for _ in 0..12 {
        r.packed()?;
    }
    let mut table = Vec::new();
    for _ in 0..sections {
        let tag = r.n::<4>()?;
        table.push((tag, r.u32()? as usize, r.u32()? as usize));
    }
    let find = |t: &[u8; 4]| table.iter().find(|(tag, _, _)| tag == t).map(|&(_, o, s)| (o, s));
    let mut pools = Pools {
        strings: vec![String::new()],
        vectors: vec![],
        quats: vec![],
        floats: vec![],
        colours: vec![],
        figures: vec![],
        keyp: vec![],
        keyd: vec![],
        named: vec![],
        shared: vec![],
        compounds: vec![],
    };
    if let Some((o, _)) = find(b"STRN") {
        let mut s = R { d, p: o };
        let _len = s.u32()?;
        let n = s.u16()?;
        for _ in 0..n {
            pools.strings.push(s.cstr()?);
        }
    }
    let each = |tag: &[u8; 4], f: &mut dyn FnMut(&mut R) -> Result<(), String>| -> Result<(), String> {
        if let Some((o, sz)) = find(tag) {
            let mut s = R { d, p: o };
            while s.p < o + sz {
                f(&mut s)?;
            }
        }
        Ok(())
    };
    each(b"VECT", &mut |s| {
        pools.vectors.push([s.f32()?, s.f32()?, s.f32()?]);
        Ok(())
    })?;
    each(b"QUAT", &mut |s| {
        pools.quats.push([s.f32()?, s.f32()?, s.f32()?, s.f32()?]);
        Ok(())
    })?;
    each(b"FLOT", &mut |s| {
        pools.floats.push(s.f32()?);
        Ok(())
    })?;
    each(b"COLR", &mut |s| {
        pools.colours.push(s.n::<4>()?);
        Ok(())
    })?;
    each(b"CUST", &mut |s| {
        let len = s.i32()? as usize;
        let start = s.p;
        let (w, h) = (s.f32()?, s.f32()?);
        let n = s.i32()? as usize;
        s.p += n * 24;
        if s.p - start != len {
            return Err("figure length mismatch".into());
        }
        pools.figures.push((w, h, n));
        Ok(())
    })?;
    each(b"KEYP", &mut |s| {
        pools.keyp.push(s.packed()?);
        Ok(())
    })?;
    each(b"KEYD", &mut |s| {
        let frame = s.packed()?;
        // As the 17559 dashboard reads it (0x9218dbf0 in AvatarEditor.xex): the curve is flags & 0x3F and the
        // direction flags >> 6 (0 in, 1 out, 2 in-out). Curve 2 carries three signed bytes (ease in, ease out and
        // scale, in percent), curves 7, 10, 11 and 12 a VECT index whose first two values are their parameters, the
        // rest nothing.
        let flags = s.u8()?;
        let (curve, dir) = (flags & 0x3F, flags >> 6);
        let d = ["", ".out", ".inout", ".dir3"][dir as usize];
        let interp = match curve {
            0 => "linear".to_string(),
            1 => "none".to_string(),
            2 => {
                let e = s.n::<3>()?;
                format!("ease({},{},{}){d}", e[0] as i8, e[1] as i8, e[2] as i8)
            }
            7 | 10 | 11 | 12 => {
                let v = pools
                    .vectors
                    .get(s.packed()? as usize)
                    .copied()
                    .ok_or("keyframe curve vector out of range")?;
                format!("c{curve}({},{}){d}", v[0], v[1])
            }
            3..=9 => format!("c{curve}{d}"),
            _ => return Err(format!("keyframe curve {curve}")),
        };
        let prop = s.packed()?;
        pools.keyd.push((frame, interp, prop));
        Ok(())
    })?;
    let strings = pools.strings.clone();
    let mut named = Vec::new();
    each(b"NAME", &mut |s| {
        let name = strings.get(s.packed()? as usize).cloned().unwrap_or_default();
        let frame = s.packed()?;
        let cmd = s.u8()?;
        let target = if (2..=4).contains(&cmd) {
            strings.get(s.packed()? as usize).cloned().unwrap_or_default()
        } else {
            String::new()
        };
        let command = ["Stop", "Play", "GoTo", "GoToAndPlay", "GoToAndStop"]
            .get(cmd as usize)
            .unwrap_or(&"?")
            .to_string();
        named.push(Named {
            name,
            frame,
            command,
            target,
        });
        Ok(())
    })?;
    pools.named = named;
    let (o, _) = find(b"DATA").ok_or("no DATA section")?;
    let mut rd = R { d, p: o };
    let root = read_object(&mut rd, &mut pools, schema)?;
    Ok(Xur { root })
}

fn value(r: &mut R, pools: &mut Pools, schema: &Schema, pd: &PropDef) -> Result<V, String> {
    let idx = |i: u32, n: usize, what: &str| {
        if (i as usize) < n {
            Ok(i as usize)
        } else {
            Err(format!("{what} index {i} out of range ({n})"))
        }
    };
    Ok(match pd.kind {
        Kind::Bool => V::Bool(r.u8()? > 0),
        Kind::Integer | Kind::Unsigned => V::Int(r.packed()?),
        Kind::String => V::Str(pools.strings[idx(r.packed()?, pools.strings.len(), "string")?].clone()),
        Kind::Float => V::Float(pools.floats[idx(r.packed()?, pools.floats.len(), "float")?]),
        Kind::Vector => V::Vector(pools.vectors[idx(r.packed()?, pools.vectors.len(), "vector")?]),
        Kind::Quaternion => V::Quat(pools.quats[idx(r.packed()?, pools.quats.len(), "quaternion")?]),
        Kind::Colour => V::Colour(pools.colours[idx(r.packed()?, pools.colours.len(), "colour")?]),
        Kind::Custom => {
            // a byte offset into CUST: figure k starts after the 0x10 + 0x18 * points bytes of every figure before it
            let off = r.packed()? as usize;
            let mut acc = 0;
            let mut found = None;
            for (k, f) in pools.figures.iter().enumerate() {
                if acc == off {
                    found = Some(k);
                    break;
                }
                acc += 0x10 + f.2 * 0x18;
            }
            V::Figure(found.ok_or(format!("figure offset {off:#x} matches no figure"))?)
        }
        Kind::Object => {
            let i = r.packed()? as usize;
            if i < pools.compounds.len() {
                return Ok(V::Compound(pools.compounds[i].clone()));
            }
            let cname = COMPOUND
                .iter()
                .find(|(p, _)| *p == pd.name)
                .map(|(_, c)| *c)
                .ok_or(format!("compound property {}", pd.name))?;
            let class = schema.class(cname).ok_or(format!("schema has no {cname}"))?.clone();
            let _declared = r.packed()?;
            let mask = r.packed()?;
            let mut props = Vec::new();
            for (i, p) in class.props.iter().enumerate() {
                if mask & (1 << i) != 0 {
                    props.push(prop(r, pools, schema, p)?);
                }
            }
            pools.compounds.push(props.clone());
            V::Compound(props)
        }
    })
}

fn prop(r: &mut R, pools: &mut Pools, schema: &Schema, pd: &PropDef) -> Result<Prop, String> {
    let value = if pd.indexed {
        let n = r.u8()?;
        V::List((0..n).map(|_| value(r, pools, schema, pd)).collect::<Result<_, _>>()?)
    } else {
        value(r, pools, schema, pd)?
    };
    Ok(Prop {
        name: pd.name.clone(),
        value,
    })
}

fn read_object(r: &mut R, pools: &mut Pools, schema: &Schema) -> Result<Element, String> {
    let ci = r.packed()? as usize;
    let flags = r.u8()?;
    let class = pools.strings.get(ci).cloned().ok_or("class name index out of range")?;
    let mut el = Element {
        class: class.clone(),
        ..Default::default()
    };
    if flags & 1 != 0 {
        let h = schema.hierarchy(&class).ok_or(format!("class {class} is not in the schema"))?;
        let defs: Vec<Vec<PropDef>> = h.iter().map(|c| c.props.clone()).collect();
        let declared = r.packed()? as usize;
        for cdefs in &defs {
            let mask = r.packed()?;
            for (i, pd) in cdefs.iter().enumerate() {
                if mask & (1 << i) != 0 {
                    el.props.push(prop(r, pools, schema, pd)?);
                }
            }
        }
        if el.props.len() != declared {
            return Err(format!("{class}: {declared} properties declared, {} read", el.props.len()));
        }
        pools.shared.push(el.props.clone());
    } else if flags & 8 != 0 {
        let i = r.packed()? as usize;
        el.props = pools.shared.get(i).cloned().ok_or("shared property list out of range")?;
    }
    if flags & 2 != 0 {
        let n = r.packed()?;
        for _ in 0..n {
            el.children.push(read_object(r, pools, schema)?);
        }
    }
    if flags & 4 != 0 {
        let n = r.packed()? as usize;
        if n > 0 {
            let base = r.packed()? as usize;
            el.named = pools.named.get(base..base + n).ok_or("named frames out of range")?.to_vec();
        }
        if el.children.is_empty() {
            return Ok(el);
        }
        let tn = r.packed()?;
        for _ in 0..tn {
            let t = timeline(r, pools, schema, &el)?;
            el.timelines.push(t);
        }
    }
    Ok(el)
}

fn find_by_id<'a>(el: &'a Element, id: &str) -> Option<&'a Element> {
    el.children.iter().find_map(|c| if c.id() == id { Some(c) } else { find_by_id(c, id) })
}

fn timeline(r: &mut R, pools: &mut Pools, schema: &Schema, parent: &Element) -> Result<Timeline, String> {
    let target = pools.strings.get(r.packed()? as usize).cloned().ok_or("timeline target out of range")?;
    let el = find_by_id(parent, &target).ok_or(format!("timeline target {target} is not a child"))?;
    let mut h = schema.hierarchy(&el.class).ok_or(format!("class {} is not in the schema", el.class))?;
    h.reverse();
    let n = r.packed()?;
    let mut defs: Vec<PropDef> = Vec::new();
    let mut indices: Vec<Option<u32>> = Vec::new();
    for _ in 0..n {
        let b = r.u8()?;
        let (depth, indexed) = (b & 0x7F, b & 0x80 != 0);
        let ci = r.u8()? as usize;
        let mut class = h.get(ci).ok_or("timeline class index out of range")?.to_owned().clone();
        let mut pi = 0usize;
        for j in 0..depth {
            pi = r.u8()? as usize;
            let pd = class.props.get(pi).ok_or("timeline property index out of range")?.clone();
            if j + 1 != depth {
                let cname = COMPOUND
                    .iter()
                    .find(|(p, _)| *p == pd.name)
                    .map(|(_, c)| *c)
                    .ok_or(format!("compound step {}", pd.name))?;
                class = schema.class(cname).ok_or(format!("schema has no {cname}"))?.clone();
            }
        }
        defs.push(class.props[pi].clone());
        indices.push(if indexed { Some(r.packed()?) } else { None });
    }
    let kn = r.packed()? as usize;
    let base = r.packed()? as usize;
    let mut keys = Vec::new();
    for k in 0..kn {
        let (frame, interp, first) = pools.keyd.get(base + k).cloned().ok_or("keyframe out of range")?;
        let mut vals = Vec::new();
        for (i, pd) in defs.iter().enumerate() {
            let raw = *pools.keyp.get(first as usize + i).ok_or("keyframe property out of range")? as usize;
            let v = match pd.kind {
                Kind::String => V::Str(pools.strings.get(raw).cloned().unwrap_or_default()),
                Kind::Float => V::Float(*pools.floats.get(raw).unwrap_or(&0.0)),
                Kind::Colour => V::Colour(*pools.colours.get(raw).unwrap_or(&[0; 4])),
                Kind::Vector => V::Vector(*pools.vectors.get(raw).unwrap_or(&[0.0; 3])),
                Kind::Quaternion => V::Quat(*pools.quats.get(raw).unwrap_or(&[0.0; 4])),
                Kind::Bool => V::Bool(raw != 0),
                _ => V::Int(raw as u32),
            };
            vals.push((indices[i].map_or_else(|| pd.name.clone(), |n| format!("{}[{n}]", pd.name)), v));
        }
        keys.push((frame, interp, vals));
    }
    Ok(Timeline { target, keys })
}

fn show(v: &V) -> String {
    match v {
        V::Bool(b) => b.to_string(),
        V::Int(i) => i.to_string(),
        V::Float(f) => format!("{f}"),
        V::Str(s) => format!("{s:?}"),
        V::Colour([a, r, g, b]) => format!("argb({a},{r},{g},{b})"),
        V::Vector([x, y, z]) => format!("({x},{y},{z})"),
        V::Quat(q) => format!("{q:?}"),
        V::Figure(k) => format!("figure#{k}"),
        V::Compound(ps) => format!(
            "{{{}}}",
            ps.iter().map(|p| format!("{}={}", p.name, show(&p.value))).collect::<Vec<_>>().join(" ")
        ),
        V::List(vs) => format!("[{}]", vs.iter().map(show).collect::<Vec<_>>().join(", ")),
    }
}

fn to_json(v: &V) -> Value {
    match v {
        V::Bool(b) => json!(b),
        V::Int(i) => json!(i),
        V::Float(f) => json!(f),
        V::Str(s) => json!(s),
        V::Colour(c) => json!({"a": c[0], "r": c[1], "g": c[2], "b": c[3]}),
        V::Vector(x) => json!(x),
        V::Quat(q) => json!(q),
        V::Figure(k) => json!({"figure": k}),
        V::Compound(ps) => Value::Object(ps.iter().map(|p| (p.name.clone(), to_json(&p.value))).collect()),
        V::List(vs) => Value::Array(vs.iter().map(to_json).collect()),
    }
}

fn el_json(e: &Element) -> Value {
    json!({
        "class": e.class,
        "props": Value::Object(e.props.iter().map(|p| (p.name.clone(), to_json(&p.value))).collect()),
        "named": e.named.iter().map(|n| json!({"name": n.name, "frame": n.frame, "command": n.command, "target": n.target})).collect::<Vec<_>>(),
        "timelines": e.timelines.iter().map(|t| json!({"target": t.target, "keys": t.keys.iter().map(|(f, i, vs)| json!({"frame": f, "interp": i,
            "values": Value::Object(vs.iter().map(|(n, v)| (n.clone(), to_json(v))).collect())})).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "children": e.children.iter().map(el_json).collect::<Vec<_>>(),
    })
}

impl Xur {
    pub fn to_json(&self) -> Value {
        el_json(&self.root)
    }

    pub fn print(&self) {
        fn walk(e: &Element, depth: usize) {
            let pad = "  ".repeat(depth);
            let props: Vec<String> = e
                .props
                .iter()
                .filter(|p| p.name != "Id")
                .map(|p| format!("{}={}", p.name, show(&p.value)))
                .collect();
            println!("{pad}{} {:?} {}", e.class, e.id(), props.join(" "));
            if !e.named.is_empty() {
                println!(
                    "{pad}  frames: {}",
                    e.named.iter().map(|n| format!("{}@{}", n.name, n.frame)).collect::<Vec<_>>().join(" ")
                );
            }
            for t in &e.timelines {
                let ks: Vec<String> = t
                    .keys
                    .iter()
                    .map(|(f, i, vs)| {
                        format!(
                            "{f}{}:{}",
                            if *i == "linear" { String::new() } else { format!("/{i}") },
                            vs.iter().map(|(n, v)| format!("{n}={}", show(v))).collect::<Vec<_>>().join(",")
                        )
                    })
                    .collect();
                println!("{pad}  timeline {}: {}", t.target, ks.join(" | "));
            }
            for c in &e.children {
                walk(c, depth + 1);
            }
        }
        walk(&self.root, 0);
    }
}
