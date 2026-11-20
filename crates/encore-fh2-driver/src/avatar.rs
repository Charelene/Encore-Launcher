//! The avatar as `avdump driver` (Encore-AvatarEditor, and export.rs from Encore's editor) gives it: the 71-bone
//! skeleton with the body size applied and one part per material with its baked surface colour; and the avatar as
//! the package carries it (the head's halves merged, the head made smaller, FH2's Horizon wristband added). Positions
//! are turned on load from the avatar library's right-handed space (facing +z, left at +x) to FH2's driver rest space
//! (left-handed, facing -z, left at +x), by negating z and reversing the triangle winding. A port of avd/avatar.go,
//! avd/avatarfix.go and avd/wristband.go (itself a Go port of FH2-BodyTypeTwo's port/wristband.py, same method and
//! numbers).

use std::collections::HashMap;
use std::path::Path;

use serde::Deserialize;

use crate::grub::Bundle;
use crate::img::{self, Rgba};
use crate::math::{PI, V3, atan2, cos, gmax, gmin, hypot, pos, sin};
use crate::model::{EModel, closest_on_tri};

/// The head's size against the avatar's own (user, 2026-11-19: "maybe shrinking the head a bit").
pub const HEAD_SCALE: f64 = 0.85;

#[derive(Clone, Debug)]
pub struct ABone {
    pub name: String,
    pub parent: i64,
    pub pos: V3,
}

#[derive(Clone, Debug, Default)]
pub struct APart {
    pub name: String,
    pub mask: u32,
    pub shader: String,
    pub transparent: bool,
    /// A Horizon wristband: the default driver material it keeps.
    pub band: String,
    /// Its meshes: 1 the cockpit set, 2 LOD0 (drawn for LOD0 to LOD2).
    pub band_lod: u16,
    pub tex_file: String,
    pub tex: Rgba,
    pub p: Vec<V3>,
    pub n: Vec<V3>,
    pub uv: Vec<[f64; 2]>,
    pub j: Vec<[usize; 4]>,
    pub w: Vec<[f64; 4]>,
    pub tris: Vec<[usize; 3]>,
}

#[derive(Clone, Debug)]
pub struct Avatar {
    pub female: bool,
    pub bones: Vec<ABone>,
    pub parts: Vec<APart>,
    index: HashMap<String, usize>,
}

/// avatar.json as `avdump driver` writes it (field names matched without regard to case, as Go's encoding/json does;
/// numbers read correctly rounded).
#[derive(Deserialize, Debug, Clone)]
pub struct JsonAvatar {
    #[serde(alias = "Female")]
    pub female: bool,
    #[serde(alias = "Bones")]
    pub bones: Vec<JsonBone>,
    #[serde(alias = "Parts")]
    pub parts: Vec<JsonPart>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct JsonBone {
    pub name: String,
    pub parent: i64,
    pub pos: [f64; 3],
}

#[derive(Deserialize, Debug, Clone)]
pub struct JsonPart {
    pub name: String,
    pub mask: u32,
    pub shader: String,
    pub transparent: bool,
    pub texture: String,
    pub pos: Vec<[f64; 3]>,
    pub nrm: Vec<[f64; 3]>,
    pub uv: Vec<[f64; 2]>,
    pub joints: Vec<[usize; 4]>,
    pub weights: Vec<[f64; 4]>,
    pub tris: Vec<[usize; 3]>,
}

fn flip(p: [f64; 3]) -> V3 {
    V3::new(p[0], p[1], -p[2])
}

impl Avatar {
    /// The avatar from its export: avatar.json and each part's texture (by its file name).
    pub fn from_export(j: &JsonAvatar, textures: &HashMap<String, Rgba>) -> Result<Avatar, String> {
        let mut a = Avatar {
            female: j.female,
            bones: Vec::new(),
            parts: Vec::new(),
            index: HashMap::new(),
        };
        for (i, b) in j.bones.iter().enumerate() {
            a.bones.push(ABone {
                name: b.name.clone(),
                parent: b.parent,
                pos: flip(b.pos),
            });
            a.index.insert(b.name.clone(), i);
        }
        for p in &j.parts {
            let n = p.pos.len();
            if p.nrm.len() != n || p.uv.len() != n || p.joints.len() != n || p.weights.len() != n {
                return Err(format!("part {}: vertex lists of different lengths", p.name));
            }
            if p.joints.iter().flatten().any(|&k| k >= a.bones.len()) || p.tris.iter().flatten().any(|&v| v >= n) {
                return Err(format!("part {}: an index past its list", p.name));
            }
            let tex = textures
                .get(&p.texture)
                .ok_or_else(|| format!("part {}: no texture {}", p.name, p.texture))?
                .clone();
            a.parts.push(APart {
                name: p.name.clone(),
                mask: p.mask,
                shader: p.shader.clone(),
                transparent: p.transparent,
                tex_file: p.texture.clone(),
                tex,
                p: p.pos.iter().map(|&x| flip(x)).collect(),
                n: p.nrm.iter().map(|&x| flip(x)).collect(),
                uv: p.uv.clone(),
                j: p.joints.clone(),
                w: p.weights.clone(),
                tris: p.tris.iter().map(|t| [t[0], t[2], t[1]]).collect(),
                ..Default::default()
            });
        }
        Ok(a)
    }

    /// avd's LoadAvatar: a folder with avatar.json and the baked textures.
    pub fn load_dir(dir: &Path) -> Result<Avatar, String> {
        let raw = std::fs::read(dir.join("avatar.json")).map_err(|e| format!("{}: {e}", dir.join("avatar.json").display()))?;
        let j: JsonAvatar = serde_json::from_slice(&raw).map_err(|e| format!("avatar.json: {e}"))?;
        let mut tex = HashMap::new();
        for p in &j.parts {
            if !tex.contains_key(&p.texture) {
                tex.insert(p.texture.clone(), img::load_png(&dir.join(&p.texture))?);
            }
        }
        Avatar::from_export(&j, &tex)
    }

    pub fn index(&self, name: &str) -> i64 {
        self.index.get(name).map(|&i| i as i64).unwrap_or(-1)
    }

    pub fn joint(&self, name: &str) -> V3 {
        self.bones[self.index(name) as usize].pos
    }

    /// Parts that share their vertices exactly (the head's halves) merged into the first of them, its texture
    /// taken texel by texel from the half whose triangles cover it.
    pub fn merge_split_parts(&mut self) -> usize {
        let mut merged = 0;
        let mut out: Vec<APart> = Vec::new();
        for p in std::mem::take(&mut self.parts) {
            let Some(into) = out.iter_mut().find(|q| same_positions(q, &p)) else {
                out.push(p);
                continue;
            };
            let (w, h) = (into.tex.w, into.tex.h);
            let (ca, cb) = (coverage(into, w, h), coverage(&p, w, h));
            let mut img = Rgba::new(w, h);
            for i in 0..w * h {
                let mut src = &into.tex;
                if cb[i] && !ca[i] {
                    src = &p.tex;
                } else if !ca[i] && !cb[i] && into.tex.px[i * 4 + 3] == 0 && p.tex.px[i * 4 + 3] != 0 {
                    src = &p.tex; // the other half's dilated border
                }
                img.px[i * 4..i * 4 + 4].copy_from_slice(&src.px[i * 4..i * 4 + 4]);
            }
            into.tex = img;
            into.tris.extend_from_slice(&p.tris);
            merged += 1;
        }
        self.parts = out;
        merged
    }

    /// What the Head bone carries shrunk about the Head joint, in proportion to each vertex's Head weight.
    pub fn scale_head(&mut self, s: f64) {
        let hi = self.index("Head");
        if hi < 0 || s == 1.0 {
            return;
        }
        let hh = self.bones[hi as usize].pos;
        for p in &mut self.parts {
            for v in 0..p.p.len() {
                let mut wh = 0.0;
                for c in 0..4 {
                    if p.j[v][c] as i64 == hi {
                        wh += p.w[v][c];
                    }
                }
                if wh > 0.0 {
                    p.p[v] = hh + (p.p[v] - hh) * (1.0 - wh * (1.0 - s));
                }
            }
        }
    }

    /// The avatar as the package carries it (build, cars and verify all use this).
    pub fn for_package(mut self, default_modelbin: &[u8]) -> Result<Avatar, String> {
        self.merge_split_parts();
        self.scale_head(HEAD_SCALE);
        self.add_wristbands(default_modelbin).map_err(|e| format!("wristband: {e}"))?;
        Ok(self)
    }
}

fn same_positions(a: &APart, b: &APart) -> bool {
    if a.p.len() != b.p.len() || a.shader != b.shader || a.mask != b.mask || (a.tex.w, a.tex.h) != (b.tex.w, b.tex.h) {
        return false;
    }
    (0..a.p.len()).all(|i| (a.p[i] - b.p[i]).len() <= 1e-6 && (a.uv[i][0] - b.uv[i][0]).abs() <= 1e-6 && (a.uv[i][1] - b.uv[i][1]).abs() <= 1e-6)
}

/// Which texels of a w x h texture the part's triangles cover in UV space.
fn coverage(p: &APart, w: usize, h: usize) -> Vec<bool> {
    let mut m = vec![false; w * h];
    for t in &p.tris {
        let (mut x, mut y) = ([0f64; 3], [0f64; 3]);
        for k in 0..3 {
            x[k] = p.uv[t[k]][0] * w as f64 - 0.5;
            y[k] = p.uv[t[k]][1] * h as f64 - 0.5;
        }
        let x0 = gmin(x[0], gmin(x[1], x[2])).floor() as i64;
        let x1 = gmax(x[0], gmax(x[1], x[2])).ceil() as i64;
        let y0 = gmin(y[0], gmin(y[1], y[2])).floor() as i64;
        let y1 = gmax(y[0], gmax(y[1], y[2])).ceil() as i64;
        let area = (x[1] - x[0]) * (y[2] - y[0]) - (x[2] - x[0]) * (y[1] - y[0]);
        if area.abs() < 1e-12 {
            continue;
        }
        for py in y0.max(0)..=y1.min(h as i64 - 1) {
            for px in x0.max(0)..=x1.min(w as i64 - 1) {
                let (fx, fy) = (px as f64, py as f64);
                let w0 = ((x[1] - fx) * (y[2] - fy) - (x[2] - fx) * (y[1] - fy)) / area;
                let w1 = ((x[2] - fx) * (y[0] - fy) - (x[0] - fx) * (y[2] - fy)) / area;
                let w2 = 1.0 - w0 - w1;
                const E: f64 = -0.02;
                if w0 >= E && w1 >= E && w2 >= E {
                    m[py as usize * w + px as usize] = true;
                }
            }
        }
    }
    m
}

/// Head-ish parts: what a cockpit (first-person) LOD leaves out, like FH2's Player_LODS set (no head).
/// Component masks: 1 head, 4 hair, 0x40 headwear, 0x100 glasses, 0x400 earrings.
pub fn head_mask(m: u32) -> bool {
    m & (0x1 | 0x4 | 0x40 | 0x100 | 0x400) != 0
}

// ---- the Horizon wristband ----

const BAND_GAP: f64 = 0.0015;
const BAND_BINS: usize = 48;

struct Forearm {
    o: V3,
    b: [V3; 3],
    length: f64,
}

fn forearm_frame(e: V3, w: V3, t: V3) -> Forearm {
    let a = w - e;
    let l = a.len();
    let a = a * (1.0 / l);
    let th = t - w;
    let th = (th - a * th.dot(a)).norm();
    Forearm {
        o: w,
        b: [a, th, a.cross(th)],
        length: l,
    }
}

impl Forearm {
    fn local(&self, p: V3) -> V3 {
        let d = p - self.o;
        V3::new(d.dot(self.b[0]), d.dot(self.b[1]), d.dot(self.b[2]))
    }
    fn world(&self, l: V3) -> V3 {
        self.o + self.b[0] * l[0] + self.b[1] * l[1] + self.b[2] * l[2]
    }
    fn dir_local(&self, d: V3) -> V3 {
        V3::new(d.dot(self.b[0]), d.dot(self.b[1]), d.dot(self.b[2]))
    }
    fn dir_world(&self, l: V3) -> V3 {
        self.b[0] * l[0] + self.b[1] * l[1] + self.b[2] * l[2]
    }
}

fn bin_of(ang: f64) -> usize {
    (((ang + PI) / (2.0 * PI) * BAND_BINS as f64) as i64 as usize) % BAND_BINS
}

/// The radius around the forearm per angle bin (pick over the points in it), gaps filled, smoothed.
fn profile(local: &[V3], pick: fn(f64, f64) -> f64) -> [f64; BAND_BINS] {
    let mut prof = [0f64; BAND_BINS];
    let mut have = [false; BAND_BINS];
    for l in local {
        let ang = atan2(l[2], l[1]);
        let r = hypot(l[1], l[2]);
        let k = bin_of(ang);
        if !have[k] {
            prof[k] = r;
            have[k] = true;
        } else {
            prof[k] = pick(prof[k], r);
        }
    }
    if !have.iter().any(|&h| h) {
        return prof;
    }
    let mut filled = [0f64; BAND_BINS];
    for k in 0..BAND_BINS {
        if have[k] {
            filled[k] = prof[k];
            continue;
        }
        let (mut bi, mut ai) = (-1i64, -1i64);
        let mut d = 1;
        while d < BAND_BINS && (bi < 0 || ai < 0) {
            if bi < 0 && have[(k + BAND_BINS - d) % BAND_BINS] {
                bi = d as i64;
            }
            if ai < 0 && have[(k + d) % BAND_BINS] {
                ai = d as i64;
            }
            d += 1;
        }
        let pb = prof[(k + BAND_BINS - bi as usize) % BAND_BINS];
        let pa = prof[(k + ai as usize) % BAND_BINS];
        filled[k] = pb + (pa - pb) * bi as f64 / (bi + ai) as f64;
    }
    let mut out = [0f64; BAND_BINS];
    for k in 0..BAND_BINS {
        out[k] = (filled[(k + BAND_BINS - 1) % BAND_BINS] + 2.0 * filled[k] + filled[(k + 1) % BAND_BINS]) / 4.0;
    }
    out
}

fn profile_at(prof: &[f64; BAND_BINS], ang: f64) -> f64 {
    let n = BAND_BINS as i64;
    let x = (ang + PI) / (2.0 * PI) * BAND_BINS as f64 - 0.5;
    let i0 = x.floor() as i64;
    let f = x - i0 as f64;
    prof[(((i0 % n) + n) % n) as usize] * (1.0 - f) + prof[((((i0 + 1) % n) + n) % n) as usize] * f
}

#[derive(Clone, Copy)]
struct Sv {
    p: V3,
    j: [usize; 4],
    w: [f64; 4],
}

impl Avatar {
    /// FH2's 11 Horizon wristbands (the default driver's cockpit and LOD0 meshes, their names and materials) fitted
    /// to the avatar's right wrist and appended as parts.
    pub fn add_wristbands(&mut self, default_modelbin: &[u8]) -> Result<(), String> {
        let em = EModel::load(default_modelbin)?;
        let bn = Bundle::parse(default_modelbin)?;
        let mut mat_by_id: HashMap<i32, String> = HashMap::new();
        for bl in bn.of("MatI") {
            if let Some(id) = bl.ident() {
                mat_by_id.insert(id, bl.name());
            }
        }
        let bw = em.bind_world();
        let idx = |n: &str| em.bones.iter().position(|b| b.name == n);
        let (Some(je), Some(jw), Some(jt)) = (idx("RightForearm"), idx("RightFingerBase"), idx("RightHandThumb1")) else {
            return Err("default driver: right forearm joints not found".into());
        };
        let src = forearm_frame(pos(&bw[je]), pos(&bw[jw]), pos(&bw[jt]));
        struct BandMesh {
            name: String,
            lod: u16,
            g: crate::model::Geo,
            mat: String,
        }
        let mut bands = Vec::new();
        let mut inner = Vec::new();
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for m in &em.meshes {
            let Some(mname) = mat_by_id.get(&(m.material as i32)) else { continue };
            if m.material < 0 || !mname.starts_with("wrist_band") || m.lod_mask & 3 == 0 {
                continue;
            }
            let g = em.geo(m)?;
            if g.uv.len() != g.p.len() {
                return Err(format!("default driver: {} has no TEXCOORD0", m.name));
            }
            if m.lod_mask & 2 != 0 {
                for &p in &g.p {
                    let l = src.local(p);
                    inner.push(l);
                    lo = gmin(lo, l[0]);
                    hi = gmax(hi, l[0]);
                }
            }
            bands.push(BandMesh {
                name: m.name.clone(),
                lod: m.lod_mask & 3,
                g,
                mat: mname.clone(),
            });
        }
        if bands.is_empty() {
            return Err("default driver: no wrist_band meshes".into());
        }
        let r_in = profile(&inner, gmin);
        let dst = forearm_frame(self.joint("ElbowRight"), self.joint("WristRight"), self.joint("FingerThumbRight"));
        let k = dst.length / src.length;
        let mut surf: Vec<[Sv; 3]> = Vec::new();
        let mut near = Vec::new();
        for p in &self.parts {
            if head_mask(p.mask) {
                continue;
            }
            for t in &p.tris {
                let l0 = dst.local(p.p[t[0]]);
                if l0[0] < lo * k - 0.04 || l0[0] > hi * k + 0.04 {
                    continue;
                }
                surf.push([0, 1, 2].map(|c| Sv {
                    p: p.p[t[c]],
                    j: p.j[t[c]],
                    w: p.w[t[c]],
                }));
            }
            let inside = |l: V3| l[0] >= lo * k - 0.01 && l[0] <= hi * k + 0.01 && hypot(l[1], l[2]) < 0.07;
            const NB: usize = 8;
            for t in &p.tris {
                let (a0, a1, a2) = (dst.local(p.p[t[0]]), dst.local(p.p[t[1]]), dst.local(p.p[t[2]]));
                if gmax(a0[0], gmax(a1[0], a2[0])) < lo * k - 0.01 || gmin(a0[0], gmin(a1[0], a2[0])) > hi * k + 0.01 {
                    continue;
                }
                for i in 0..=NB {
                    for j in 0..=NB - i {
                        let (u, w) = (i as f64 / NB as f64, j as f64 / NB as f64);
                        let l = a0 * (1.0 - u - w) + a1 * u + a2 * w;
                        if inside(l) {
                            near.push(l);
                        }
                    }
                }
            }
        }
        if near.len() < 12 {
            return Err(format!("no wrist surface found under the band ({} points)", near.len()));
        }
        let r_skin = profile(&near, gmax);
        let mut tint = Rgba::new(4, 4);
        for (i, v) in tint.px.iter_mut().enumerate() {
            *v = [150, 70, 200, 255][i % 4];
        }
        for b in bands {
            let mut part = APart {
                name: b.name.clone(),
                mask: 0x200,
                shader: "band".into(),
                tex: tint.clone(),
                band: b.mat.clone(),
                band_lod: b.lod,
                ..Default::default()
            };
            for (i, &x) in b.g.p.iter().enumerate() {
                let l = src.local(x);
                let ang = atan2(l[2], l[1]);
                let r = hypot(l[1], l[2]);
                let r2 = r - profile_at(&r_in, ang) + profile_at(&r_skin, ang) + BAND_GAP;
                let p = dst.world(V3::new(l[0] * k, r2 * cos(ang), r2 * sin(ang)));
                let n = dst.dir_world(src.dir_local(b.g.n[i])).norm();
                part.p.push(p);
                part.n.push(n);
                part.uv.push(b.g.uv[i]);
                // skinned like the surface point under it (the closest point of the wrist's triangles)
                let mut acc: HashMap<usize, f64> = HashMap::new();
                let (mut best_d, mut bi) = (f64::INFINITY, -1i64);
                let mut bary = [0f64; 3];
                for (ti, t) in surf.iter().enumerate() {
                    let (q, w) = closest_on_tri(p, t[0].p, t[1].p, t[2].p);
                    let d = (q - p).len();
                    if d < best_d {
                        best_d = d;
                        bi = ti as i64;
                        bary = w;
                    }
                }
                if bi >= 0 {
                    for c in 0..3 {
                        for q in 0..4 {
                            let s = surf[bi as usize][c];
                            if s.w[q] > 0.0 {
                                *acc.entry(s.j[q]).or_insert(0.0) += s.w[q] * bary[c];
                            }
                        }
                    }
                }
                let mut list: Vec<(usize, f64)> = acc.into_iter().collect();
                list.sort_by(|x, y| {
                    if x.1 != y.1 {
                        y.1.partial_cmp(&x.1).unwrap_or(std::cmp::Ordering::Equal)
                    } else {
                        x.0.cmp(&y.0)
                    }
                });
                let (mut jj, mut ww) = ([0usize; 4], [0f64; 4]);
                let mut tw = 0.0;
                for q in 0..4.min(list.len()) {
                    jj[q] = list[q].0;
                    ww[q] = list[q].1;
                    tw += list[q].1;
                }
                for v in ww.iter_mut() {
                    *v /= tw;
                }
                part.j.push(jj);
                part.w.push(ww);
            }
            part.tris = b.g.tris.iter().map(|t| [t[0] as usize, t[1] as usize, t[2] as usize]).collect();
            self.parts.push(part);
        }
        Ok(())
    }
}
