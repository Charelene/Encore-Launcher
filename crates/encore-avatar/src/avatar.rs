//! Assembles an avatar from a manifest and the stock pack: body, head, worn parts, face textures, head shape
//! patches and the clothes' hiding templates, ready for `shade::render`. Stock assets only (marketplace ids are
//! skipped).

use crate::{manifest, mesh, patch, shade, strb, texture, toc};
use std::collections::HashMap;

fn half(h: u16) -> f32 {
    let s = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let e = ((h >> 10) & 0x1f) as i32;
    let m = (h & 0x3ff) as f32;
    s * match e {
        0 => m * 2f32.powi(-24),
        31 => f32::INFINITY,
        _ => (1.0 + m / 1024.0) * 2f32.powi(e - 15),
    }
}

/// The packed normal at vertex +0x0C: x 11 bits, y 11 bits, z 10 bits, signed normalized (XAM negates the
/// top 10 bits together with z for right-handed space, 0x819747d8).
fn normal(p: u32) -> [f32; 3] {
    let sx = |v: u32, bits: u32| {
        let m = 1u32 << (bits - 1);
        let v = v & ((1 << bits) - 1);
        let s = if v & m != 0 { v as i32 - (1 << bits) } else { v as i32 };
        (s as f32 / (m - 1) as f32).clamp(-1.0, 1.0)
    };
    let n = [sx(p, 11), sx(p >> 11, 11), sx(p >> 22, 10)];
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
    [n[0] / l, n[1] / l, n[2] / l]
}

/// Bone weights (four bytes, little-endian order, summing to 255) and bone indices (four bytes).
fn skin(weights: u32, bones: u32) -> [(u8, f32); 4] {
    let (w, b) = (weights.to_le_bytes(), bones.to_le_bytes());
    [0, 1, 2, 3].map(|k| (b[k], w[k] as f32 / 255.0))
}

fn rgb(argb: u32) -> [f32; 3] {
    [
        ((argb >> 16) & 0xff) as f32 / 255.0,
        ((argb >> 8) & 0xff) as f32 / 255.0,
        (argb & 0xff) as f32 / 255.0,
    ]
}

fn decode_tex(t: &texture::Texture, slice: usize) -> Option<shade::Tex> {
    if t.empty {
        return None;
    }
    t.decode(slice).ok().map(|rgba| shade::Tex {
        w: t.width as usize,
        h: t.height as usize,
        rgba: std::sync::Arc::new(rgba),
        border: false,
        layers: 1,
    })
}

/// Every slice of a texture, one after another (the face layers' expression slices).
fn decode_all(t: &texture::Texture) -> Option<shade::Tex> {
    if t.empty {
        return None;
    }
    let n = (t.slices as usize).max(1);
    let mut rgba = Vec::new();
    for s in 0..n {
        rgba.extend(t.decode(s).ok()?);
    }
    Some(shade::Tex {
        w: t.width as usize,
        h: t.height as usize,
        rgba: std::sync::Arc::new(rgba),
        border: false,
        layers: n,
    })
}

pub struct Asset<'a> {
    pub index: usize,
    pub name: String,
    pub blob: &'a [u8],
    pub mask: u32,
}

pub fn stock<'a>(t: &'a toc::Toc<'_>, id: &[u8]) -> Option<Asset<'a>> {
    if id.iter().all(|&b| b == 0) || id[8..16] != manifest::STOCK_TAIL {
        return None;
    }
    let idx = u16::from_be_bytes([id[4], id[5]]) as usize;
    if idx >= t.count {
        return None;
    }
    let r = t.rec(idx);
    let (bo, bs) = r.blob();
    Some(Asset {
        index: idx,
        name: t.string(r.name_off(1)),
        blob: t.d.get(bo as usize..(bo + bs) as usize)?,
        mask: r.flags(),
    })
}

/// One sub-mesh's material: its shader, texture bindings and shader constants. The shader index picks the
/// shader pair (the library's opaque pass draws 2, 0, 4 in that order, FUN_9214da80; its blended pass 1, 3,
/// FUN_9214dcf8): 0 body_opaque, 1 body_transparent, 2 body_shiny_opaque, 3 body_shiny_transparent, 4
/// head_opaque. Element kind 3 is (id, four floats), written to the pixel register the library's table at
/// renderer+0x284 names (filled at 0x9214bd38): 0x19 -> c214 `Reflectivity`, 0x1A -> c213 `Transparency`,
/// 0x1B -> c5 `rimLightColour`. A constant the shader does not declare is ignored.
#[derive(Clone)]
pub struct Sub {
    pub tris: std::ops::Range<usize>,
    pub binds: Vec<(u32, u16)>,
    /// The shader index (0..4).
    pub shader: u32,
    /// c214 on the shiny shaders (2, 3), else None.
    pub reflect: Option<f32>,
    /// c213 on the transparent shaders (1, 3), else None.
    pub transparency: Option<f32>,
    /// c5 `rimLightColour` (id 0x1B, semantic 27; FUN_9214d470 writes it per material): rgb and the rim power.
    pub rim: Option<[f32; 4]>,
}

#[derive(Clone)]
/// A decoded mesh part before shading: vertices, triangles, texture bindings, textures and the byte offset of
/// every vertex in the mesh's vertex region (patch records address vertices by that offset).
pub struct Built {
    pub verts: Vec<shade::Vert>,
    pub tris: Vec<[u32; 3]>,
    pub binds: Vec<(u32, u16)>,
    pub texs: Vec<texture::Texture>,
    pub offsets: Vec<u32>,
    /// Per original triangle: still drawn (hiding templates clear it).
    pub alive: Vec<bool>,
    pub subs: Vec<Sub>,
}

/// The x of the first vertex of an asset's first mesh part, as the editor reads it to tell which side a one-sided
/// accessory sits on (0x920df5d0: the loaded mesh's part count at +0x14 and parts at +0x2c, part 0's vertex count
/// at +0x1e8 and vertex data at +0x1f8, the position's x first). None without a mesh part or vertices.
pub fn first_vertex_x(a: &Asset) -> Option<f32> {
    let s = strb::Strb::open(a.blob).ok()?;
    let b = s.blocks().ok()?.into_iter().find(|b| b.kind == 3)?;
    let raw = strb::unpack(a.blob.get(b.data..b.data + b.len as usize)?).ok()?;
    let m = mesh::parse(&raw).ok()?;
    m.subs.first()?.pos.first().map(|p| p[0])
}

/// Mesh block `which` (0 = first) of an asset.
fn mesh_part(a: &Asset, which: usize) -> Result<Option<Built>, String> {
    let s = strb::Strb::open(a.blob)?;
    let Some(b) = s.blocks()?.into_iter().filter(|b| b.kind == 3).nth(which) else {
        return Ok(None);
    };
    let raw = strb::unpack(&a.blob[b.data..b.data + b.len as usize])?;
    let m = mesh::parse(&raw)?;
    let mut out = Built {
        verts: Vec::new(),
        tris: Vec::new(),
        binds: Vec::new(),
        texs: Vec::new(),
        offsets: Vec::new(),
        alive: Vec::new(),
        subs: Vec::new(),
    };
    let mut off = 0u32;
    for sm in &m.subs {
        let base = out.verts.len() as u32;
        let t0 = out.tris.len();
        for (i, p) in sm.pos.iter().enumerate() {
            let f = sm.fields[i];
            let r = &sm.raw16[i];
            let uv = r.chunks(2).filter(|c| c.len() == 2).map(|c| [half(c[0]), half(c[1])]).collect();
            let alpha = (f[3] >> 24) as f32 / 255.0;
            out.verts.push(shade::Vert {
                pos: *p,
                nrm: normal(f[0]),
                uv,
                col: rgb(f[3]),
                alpha,
                skin: skin(f[1], f[2]),
            });
            out.offsets.push(off);
            off += sm.stride;
        }
        for t in sm.idx.chunks(3) {
            if t.len() == 3 {
                out.tris.push([t[0] + base, t[1] + base, t[2] + base]);
            }
        }
        let shiny = sm.id == 2 || sm.id == 3;
        let blended = sm.id == 1 || sm.id == 3;
        let mut sub = Sub {
            tris: t0..out.tris.len(),
            binds: Vec::new(),
            shader: sm.id,
            reflect: shiny.then_some(0.0),
            transparency: blended.then_some(0.0),
            rim: None,
        };
        for e in &sm.elements {
            let kind = u32::from_le_bytes([e[0], e[1], e[2], e[3]]);
            let id = u32::from_le_bytes([e[4], e[5], e[6], e[7]]);
            if kind == 1 {
                sub.binds.push((id, u16::from_le_bytes([e[8], e[9]])));
            } else if kind == 3 {
                let x = f32::from_le_bytes([e[8], e[9], e[10], e[11]]);
                match id {
                    0x19 if shiny => sub.reflect = Some(x),
                    0x1a if blended => sub.transparency = Some(x),
                    0x1b => {
                        let f = |k: usize| {
                            e.get(8 + 4 * k..12 + 4 * k)
                                .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                                .unwrap_or(0.0)
                        };
                        sub.rim = Some([f(0), f(1), f(2), f(3)]);
                    }
                    _ => {}
                }
            }
        }
        out.binds.extend(sub.binds.iter().copied());
        out.subs.push(sub);
    }
    out.alive = vec![true; out.tris.len()];
    let mut at = m.textures_at;
    for _ in 0..m.header[6] {
        let (t, next) = texture::read(&raw, at, true)?;
        out.texs.push(t);
        at = next;
    }
    Ok(Some(out))
}

/// The block-4 patches of an asset.
fn patches_of(blob: &[u8]) -> Result<Vec<patch::Patch>, String> {
    let s = strb::Strb::open(blob)?;
    let mut v = Vec::new();
    for b in s.blocks()?.iter().filter(|b| b.kind == 4) {
        v.push(patch::parse(&blob[b.data..b.data + b.len as usize])?);
    }
    Ok(v)
}

/// Applies a patch: replaced vertices take the patch's position and packed fields (normal, colour; texture
/// coordinates stay), dropped triangles go. Returns (vertices replaced, triangles dropped).
fn apply(b: &mut Built, p: &patch::Patch) -> (usize, usize) {
    let mut replaced = 0;
    for (off, pos, f) in &p.vertices {
        if let Ok(i) = b.offsets.binary_search(off) {
            let v = &mut b.verts[i];
            v.pos = *pos;
            v.nrm = normal(f[0]);
            v.col = rgb(f[3]);
            v.skin = skin(f[1], f[2]);
            replaced += 1;
        }
    }
    // Triangle numbers refer to the original index list, so drops are marked and removed at the end; several
    // templates (top, bottoms, shoes) patch the same body.
    let mut dropped = 0;
    for &t in &p.dropped {
        if let Some(alive) = b.alive.get_mut(t as usize) {
            if *alive {
                *alive = false;
                dropped += 1;
            }
        }
    }
    (replaced, dropped)
}

/// The record a companion slot of a record names (+0x9C, +0xAC), as an asset.
fn companion<'a>(t: &'a toc::Toc<'_>, index: usize, slot: usize) -> Option<Asset<'a>> {
    let r = t.rec(index);
    let o = 0x9c + 16 * slot;
    stock(t, &r.raw[o..o + 16])
}

/// Decoded meshes, textures and patches by pack record, so an editor can rebuild an avatar after every change
/// without unpacking the same assets again.
#[derive(Default)]
pub struct Cache {
    meshes: HashMap<(usize, usize), Option<Built>>,
    texs: HashMap<(usize, usize, usize), Option<shade::Tex>>,
    patches: HashMap<usize, Vec<patch::Patch>>,
    faces: HashMap<usize, (u32, u32, Option<shade::Tex>)>,
}

impl Cache {
    fn mesh(&mut self, a: &Asset, which: usize) -> Result<Option<Built>, String> {
        if let Some(b) = self.meshes.get(&(a.index, which)) {
            return Ok(b.clone());
        }
        let b = mesh_part(a, which)?;
        self.meshes.insert((a.index, which), b.clone());
        Ok(b)
    }

    fn tex(&mut self, index: usize, which: usize, b: &Built, binds: &[(u32, u16)], bind: u32) -> Option<shade::Tex> {
        let &(_, ti) = binds.iter().find(|x| x.0 == bind)?;
        self.texs
            .entry((index, which, ti as usize))
            .or_insert_with(|| b.texs.get(ti as usize).and_then(|tx| decode_tex(tx, 0)))
            .clone()
    }

    fn patches(&mut self, a: &Asset) -> Result<Vec<patch::Patch>, String> {
        if let Some(p) = self.patches.get(&a.index) {
            return Ok(p.clone());
        }
        let p = patches_of(a.blob)?;
        self.patches.insert(a.index, p.clone());
        Ok(p)
    }

    /// A face part: (asset kind, descriptor slot, its block-2 texture as a face layer).
    fn face(&mut self, a: &Asset) -> Result<(u32, u32, Option<shade::Tex>), String> {
        if let Some(f) = self.faces.get(&a.index) {
            return Ok(f.clone());
        }
        let (_, _, kind, slot, _) = strb::descriptor(a.blob)?;
        let mut layer = None;
        if kind != 3 {
            for (_, bk, _, tx) in texture::of_asset(a.blob)? {
                if bk == 2 {
                    layer = decode_all(&tx).map(|mut t| {
                        t.border = true;
                        t
                    });
                }
            }
        }
        let f = (kind, slot, layer);
        self.faces.insert(a.index, f.clone());
        Ok(f)
    }
}

/// Choices a manifest does not carry: the colour variant (palette) picked for each record that has several.
#[derive(Default, Clone)]
pub struct Look {
    pub palettes: HashMap<usize, usize>,
}

/// A record's colour variants: byte 7's high nibble counts them, each three RGB colours (CustomColor1..3)
/// from +8; the low nibble is how many of the three differ (reading: 1, 2 or 3, the editor's one-, two- and
/// three-colour buttons).
pub fn palettes(t: &toc::Toc, index: usize) -> Vec<[[u8; 3]; 3]> {
    let r = t.rec(index);
    let n = (r.raw[7] >> 4) as usize;
    (0..n)
        .filter_map(|p| {
            let o = 8 + 9 * p;
            let b = r.raw.get(o..o + 9)?;
            Some([[b[0], b[1], b[2]], [b[3], b[4], b[5]], [b[6], b[7], b[8]]])
        })
        .collect()
}

/// The stock asset id of a pack record: {component mask}-{record index}-{body type}-tail, the body type being
/// the record's tag byte 0 (1 male, 2 female, 3 both).
pub fn id_of(t: &toc::Toc, index: usize) -> [u8; 16] {
    let r = t.rec(index);
    let mut id = [0u8; 16];
    id[0..4].copy_from_slice(&r.flags().to_be_bytes());
    id[4..6].copy_from_slice(&(index as u16).to_be_bytes());
    id[6..8].copy_from_slice(&(r.raw[4] as u16).to_be_bytes());
    id[8..16].copy_from_slice(&manifest::STOCK_TAIL);
    id
}

/// The rim colours XAM's avatar loader writes into the materials (id 0x1B, the shaders' c5 `rimLightColour`).
/// Every stock asset carries (0, 0, 0, 1) there; the loader (0x81968d88) gives the body (component 0x2) and the
/// head (0x1) the rim of the stock skin tone nearest the avatar's skin colour (0x81967e08: 18 pairs it builds at
/// 0x81b4af90, packed skin colour against the vector, nearest by squared RGB distance, the first of equals
/// winning), and hair (0x4) the fixed vector 0x81b4af80 (0x81968920, copied from 0x816330c0 at start-up). All
/// other parts keep their asset's own. Each vector is (r, g, b) / 255 and the power 1.6.
const SKIN_RIMS: [(u32, [u8; 3]); 18] = [
    (0xff653c23, [104, 64, 47]),
    (0xffc69d71, [140, 120, 105]),
    (0xffe8dcdd, [130, 130, 130]),
    (0xff5c3c1a, [119, 71, 64]),
    (0xffaf8049, [137, 104, 70]),
    (0xffe5cab9, [130, 115, 107]),
    (0xff3b240d, [72, 45, 36]),
    (0xff8c5d2e, [109, 71, 46]),
    (0xffd4ad8e, [130, 116, 107]),
    (0xffcab7b7, [131, 120, 118]),
    (0xffd19c76, [123, 104, 89]),
    (0xffc6ab71, [132, 113, 89]),
    (0xffdda593, [140, 107, 104]),
    (0xffcd864d, [129, 80, 54]),
    (0xffb88c4c, [123, 111, 77]),
    (0xffd1886b, [115, 80, 82]),
    (0xffc36f3c, [118, 97, 85]),
    (0xff9b733e, [117, 87, 62]),
];
const HAIR_RIM: [u8; 3] = [140, 128, 103];
const RIM_POWER: f32 = 1.6;
/// The rim of clothes and accessories: our own, not read from XAM (see `build_with`).
const OTHER_RIM: [f32; 4] = [0.42, 0.42, 0.42, 1.8];

fn rim_vec(c: [u8; 3]) -> [f32; 4] {
    [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, RIM_POWER]
}

/// The rim XAM gives the body and head of an avatar with skin colour `argb` (0x81967e08).
pub fn skin_rim(argb: u32) -> [f32; 4] {
    let ch = |c: u32, s: u32| ((c >> s) & 0xff) as i32;
    let mut best = (i32::MAX, SKIN_RIMS[0].1);
    for &(skin, rim) in &SKIN_RIMS {
        let d = [16, 8, 0].iter().map(|&s| (ch(skin, s) - ch(argb, s)).pow(2)).sum::<i32>();
        if d < best.0 {
            best = (d, rim);
        }
    }
    rim_vec(best.1)
}

/// Builds every part a manifest wears. Returns the parts and a line per part for the log.
pub fn build(m: &[u8], t: &toc::Toc) -> Result<(Vec<shade::Part>, Vec<String>), String> {
    build_with(m, t, &mut Cache::default(), &Look::default())
}

/// `build` with a decode cache and the colour variants picked outside the manifest.
pub fn build_with(m: &[u8], t: &toc::Toc, cache: &mut Cache, look: &Look) -> Result<(Vec<shade::Part>, Vec<String>), String> {
    let colours: Vec<[f32; 3]> = (0..9)
        .map(|i| rgb(u32::from_be_bytes([m[0xfc + 4 * i], m[0xfd + 4 * i], m[0xfe + 4 * i], m[0xff + 4 * i]])))
        .collect();
    let mut tones = [[1.0f32; 3]; 9];
    for (i, c) in colours.iter().enumerate() {
        tones[i] = *c;
    }
    let skin = u32::from_be_bytes([m[0xfc], m[0xfd], m[0xfe], m[0xff]]);
    let mut log = Vec::new();
    let mut patches: Vec<(String, patch::Patch)> = Vec::new();
    // Face textures: each face part's block 2 goes to the head sampler its descriptor slot names
    // (XAM table 0x81632f08: 0 mouth, 1 eyes, 2 eyebrows, 3 facial hair, 4 eye shadow, 5 face paint).
    // Face shapes (kind 3: chin, nose, ears) are block-4 patches of the head.
    let slot_to_sampler = [4usize, 3, 2, 1, 5, 0];
    let mut face: [Option<shade::Tex>; 6] = Default::default();
    for s in 0..15 {
        let o = 0x0c + 16 * s;
        let Some(a) = stock(t, &m[o..o + 16]) else { continue };
        let (kind, slot, layer) = cache.face(&a)?;
        if kind == 3 {
            for p in cache.patches(&a)? {
                patches.push((format!("#{} \"{}\"", a.index, a.name), p));
            }
            continue;
        }
        if let (Some(sampler), Some(layer)) = (slot_to_sampler.get(slot as usize), layer) {
            face[*sampler] = Some(layer);
            log.push(format!("face #{} \"{}\" -> head sampler {sampler}", a.index, a.name));
        }
    }
    // Worn parts; clothes bring their hiding template (companion slot 0, mask 0x01000000).
    let mut worn = Vec::new();
    for i in 0..15 {
        let o = 0x120 + 32 * i;
        if let Some(a) = stock(t, &m[o..o + 16]) {
            worn.push((a, m[o..o + 16].to_vec()));
        }
    }
    let hat = worn.iter().any(|(a, _)| a.mask & 0x40 != 0);
    for (a, _) in &worn {
        if let Some(c) = companion(t, a.index, 0) {
            if c.mask == 0x0100_0000 {
                for p in cache.patches(&c)? {
                    patches.push((format!("#{} \"{}\"", c.index, c.name), p));
                }
            }
        }
    }
    let mut parts = Vec::new();
    for (a, id) in &worn {
        // Under headwear, hair is drawn with its "(Hat)" companion (XAM 0x819669a0 takes the hair's second mesh
        // block when the hat flag is set; GetAssetBinary merges the companion into the hair's STRB).
        let hat_hair = if hat && a.mask == 4 { companion(t, a.index, 0) } else { None };
        let src = hat_hair.as_ref().unwrap_or(a);
        let Some(mut b) = cache.mesh(src, 0)? else { continue };
        for (who, p) in &patches {
            if p.target[..] == id[..] && std::env::var("AVDUMP_NOPATCH").is_err() {
                let (r, d) = apply(&mut b, p);
                log.push(format!("  {who} patches #{}: {r} vertices replaced, {d} triangles dropped", a.index));
            }
        }
        // CustomColor1..3 (ids 0x16..0x18): the body takes the skin colour, hair the hair colour (reading; XAM
        // fills these in VMX128 code Ghidra cannot decode), other parts the record's palette picked in `look`
        // (the first when none is).
        let cc = match a.mask {
            2 => [colours[0], [0.0; 3], [0.0; 3]],
            4 => [colours[1], [0.0; 3], [0.0; 3]],
            _ => {
                let pals = palettes(t, a.index);
                match pals.get(look.palettes.get(&a.index).copied().unwrap_or(0)).or(pals.first()) {
                    Some(p) => p.map(|c| c.map(|v| v as f32 / 255.0)),
                    None => [[1.0; 3]; 3],
                }
            }
        };
        log.push(format!(
            "#{} \"{}\"{}: {} vertices, {} triangles, {} textures",
            a.index,
            a.name,
            if hat_hair.is_some() {
                format!(" as #{}", src.index)
            } else {
                String::new()
            },
            b.verts.len(),
            b.alive.iter().filter(|&&a| a).count(),
            b.texs.len()
        ));
        // One part per material: sub-meshes with the same textures and shader constants are drawn together.
        let mut groups: Vec<(&Sub, Vec<[u32; 3]>)> = Vec::new();
        for s in &b.subs {
            let tris = s.tris.clone().filter(|&k| b.alive[k]).map(|k| b.tris[k]);
            match groups.iter_mut().find(|g| {
                g.0.shader == s.shader && g.0.binds == s.binds && g.0.reflect == s.reflect && g.0.transparency == s.transparency && g.0.rim == s.rim
            }) {
                Some(g) => g.1.extend(tris),
                None => groups.push((s, tris.collect())),
            }
        }
        // c5: what XAM's loader writes over the asset's placeholder (see `SKIN_RIMS`).
        let loader_rim = match a.mask {
            1 | 2 => Some(skin_rim(skin)),
            4 => Some(rim_vec(HAIR_RIM)),
            // Clothes and accessories: not XAM's (its loader leaves their (0, 0, 0, 1)); a reconstruction, tuned by eye against the
            // console's picture of a worn outfit (the user, 2026-11-20: the console's clothes and body are glossy, Encore's clothes are flat).
            _ => Some(OTHER_RIM),
        };
        for (s, tris) in groups {
            if tris.is_empty() {
                continue;
            }
            // XAM's setter (0x819709e0) only overwrites an element the material has.
            let rim = s.rim.map(|r| loader_rim.unwrap_or(r)).unwrap_or([0.0; 4]);
            let mat = if a.mask == 1 {
                // The head half whose eyebrow and eye elements are 0x08 / 0x0A is side 1.
                let side = u8::from(s.binds.iter().any(|b| b.0 == 0x08 || b.0 == 0x0a));
                shade::Mat::Head {
                    tex: face.clone(),
                    tones,
                    side,
                    rim,
                }
            } else {
                shade::Mat::Body {
                    colour: cache.tex(src.index, 0, &b, &s.binds, 1),
                    intensity: cache.tex(src.index, 0, &b, &s.binds, 2),
                    decal: cache.tex(src.index, 0, &b, &s.binds, 3),
                    cc,
                    reflect: s.reflect,
                    transparency: s.transparency,
                    // The shiny shaders' s_envmap: the part's own texture bound to semantic 4 (FUN_9214d470).
                    env: cache.tex(src.index, 0, &b, &s.binds, 4),
                    rim,
                }
            };
            parts.push(shade::Part {
                verts: b.verts.clone(),
                tris,
                mat,
                mask: a.mask,
            });
        }
    }
    Ok((parts, log))
}
