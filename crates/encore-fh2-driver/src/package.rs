//! The "Avatar Driver" Extra Options package, built from the player's own game files and avatar. A port of
//! avd/pkg.go:
//!
//!   <pkg>/mod.json, database.json        Extra Options package (DriverModels row: MediaName Avatar)
//!   media/drivers/Avatar.zip             the avatar on the Stig's rig (FH2's own animations), and every texture
//!   media/drivers/AvatarF.zip            the avatar on FH3's female rig (FH3's female animations; with FH3 only)
//!   media/drivers/AvatarDriverAnims.zip  FH3's female in-car sets for FH2's cars, one folder per distinct set
//!   AvatarDriver.cars, AvatarDriver.rig  read by AvatarDriver.dll from fh2-mods
//!
//! Both models carry the avatar's own mesh at its own size, skinned to the rig's skin bones with bind poses of ours
//! (rig.rs); each zip's driver.gr2 is the game's own with those binds written into it and one mesh-node bone
//! renamed, so the DLL knows the rig as ours; driver.gsf is the game's own. Materials are FH2's own driver shaders
//! (pg_characters skin and clothing) with the parameter values of FH2's default driver; colour is the avatar's own
//! baked surface colour, with the diffuse alpha (which FH2's driver shaders read as ambient occlusion) set to the
//! level FH2's own drivers carry (FH2-BodyTypeTwo measured: face 36, body and clothes 29 of 255). Extra Options'
//! package format (mod.json, database.json) is RokkuDayo's.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::Path;

use sha1::{Digest, Sha1};

use crate::anim::skeleton_of;
use crate::avatar::{APart, Avatar, head_mask};
use crate::cars::{CarTable, Progress, build_car_table};
use crate::granny::{Gr2, Gr2Patch};
use crate::grub::{Blob, Bundle, Meta};
use crate::math::{V3, gmax, gmin, inv4, mul4, to_f16};
use crate::model::{Buf, EModel, FMesh};
use crate::rig::{RigBuild, RigSrc};
use crate::swatch::{self, BC4_UNORM, BC5_UNORM, BC7_SRGB, Txch};
use crate::{Games, mtpr, texture, zipr, zipw};

pub const MEDIA_NAME: &str = "Avatar";
pub const PKG_NAME: &str = "Avatar Driver";
pub const ANIM_ZIP: &str = "AvatarDriverAnims.zip";
pub const CAR_LIST: &str = "AvatarDriver.cars";
pub const RIG_LIST: &str = "AvatarDriver.rig";
pub const DRIVER_ID: i64 = 13;
/// FH2 1.0.0.64 media/stripped/gamedbRC.slt
pub const GAME_DB_SHA: &str = "4d50013dc7705de05a074e4421679e16a3a1eda0816841861b0b7139ecf45517";
const AO_FACE: u8 = 36;
const AO_BODY: u8 = 29;

// FH2 material parameter names (crc32 of the shader's names), as FH2's default driver uses them.
const P_SKIN_DIFF: u32 = 0xEE34B08B;
const P_SKIN_NRML: u32 = 0x6F3A15B9;
const P_SKIN_NRML2: u32 = 0xC518BD7D;
const P_SKIN_GLOS: u32 = 0x7E4A41E1;
const P_SKIN_HIGT: u32 = 0xB443581D;
const P_CLOTH_DIFF: u32 = 0x6DD98CD9;
const P_CLOTH_NRML: u32 = 0x90D92494;
const P_CLOTH_GLOS: u32 = 0xC02E7A6E;
const P_HAIR_DIFF: u32 = 0xEE34B08B;
const P_HAIR_GLOS1: u32 = 0x89014E9A;
const P_HAIR_GLOS2: u32 = 0x3A7E9F73;
const P_HAIR_GLOS3: u32 = 0x16F462B7;
const FLAT_BLACK: &str = r"Game:\Media\cars\_library\textures\driver\swatches\flatblack_diffuse_8f56e0a3-0f9c-4707-86e7-382b93f4e3cc.swatchbin";

fn guid_of(name: &str) -> ([u8; 16], String) {
    let h = Sha1::digest(format!("fh2-avatardriver/{name}").as_bytes());
    let mut g = [0u8; 16];
    g.copy_from_slice(&h[..16]);
    g[6] = (g[6] & 0x0f) | 0x50;
    g[8] = (g[8] & 0x3f) | 0x80;
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    (
        g,
        format!(
            "{}-{}-{}-{}-{}",
            hex(&g[0..4]),
            hex(&g[4..6]),
            hex(&g[6..8]),
            hex(&g[8..10]),
            hex(&g[10..16])
        ),
    )
}

fn tex_game(member: &str) -> String {
    format!(
        r"Game:\Media\drivers\{}\{}",
        MEDIA_NAME.to_lowercase(),
        member.replace('/', "\\").to_lowercase()
    )
}

/// The lower-case name with every run of other characters than a-z and 0-9 made one `_`, trimmed of `_`.
pub fn stem_of(s: &str) -> String {
    let mut out = String::new();
    let mut run = false;
    for c in s.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
            run = false;
        } else if !run {
            out.push('_');
            run = true;
        }
    }
    out.trim_matches('_').to_string()
}

struct TexJob {
    member: String,
    rgba: Vec<u8>,
    w: usize,
    h: usize,
    fmt: u32,
    tmpl: Txch,
}

/// The package's textures: queued as the materials name them, encoded together.
struct TexSet {
    jobs: Vec<TexJob>,
    known: HashMap<String, usize>,
    tmpl: HashMap<&'static str, Txch>,
}

impl TexSet {
    fn new(g: &Games) -> Result<TexSet, String> {
        let lib = g.fh2_cars().join("_library").join("Textures.zip");
        let mut z = zipr::Zip::open(&lib)?;
        let names = z.names();
        let mut tmpl = HashMap::new();
        for kind in ["diff", "mask", "nrml"] {
            let pre = format!("driver/swatches/stighelmet_{kind}_");
            for (i, n) in names.iter().enumerate() {
                if n.to_lowercase().starts_with(&pre) {
                    tmpl.insert(kind, swatch::header(&z.read_index(i)?)?);
                }
            }
            if !tmpl.contains_key(kind) {
                return Err(format!("no stighelmet_{kind} template in {}", lib.display()));
            }
        }
        Ok(TexSet {
            jobs: Vec::new(),
            known: HashMap::new(),
            tmpl,
        })
    }

    /// One texture (RGBA8, sRGB bytes for an sRGB format) as Textures/<stem>_<guid>.swatchbin; its game path.
    fn add(&mut self, stem: &str, rgba: Vec<u8>, w: usize, h: usize, fmt: u32, tmpl: &str) -> String {
        let (g, gs) = guid_of(stem);
        let member = format!("Textures/{stem}_{gs}.swatchbin");
        if !self.known.contains_key(&member) {
            let mut t = self.tmpl[tmpl];
            t.guid = g;
            self.known.insert(member.clone(), self.jobs.len());
            self.jobs.push(TexJob {
                member: member.clone(),
                rgba,
                w,
                h,
                fmt,
                tmpl: t,
            });
        }
        tex_game(&member)
    }

    fn flat(&mut self, stem: &str, px: [u8; 4], fmt: u32, tmpl: &str) -> String {
        const N: usize = 64;
        let b: Vec<u8> = (0..N * N).flat_map(|_| px).collect();
        self.add(stem, b, N, N, fmt, tmpl)
    }

    /// Every queued texture encoded, tiled and wrapped as a swatchbin.
    fn encode(self, progress: Progress) -> Result<BTreeMap<String, Vec<u8>>, String> {
        let mut out = BTreeMap::new();
        let n = self.jobs.len();
        for (i, j) in self.jobs.into_iter().enumerate() {
            let tex = texture::from_rgba(&j.rgba, j.w, j.h, j.fmt).map_err(|e| format!("{}: {e}", j.member))?;
            let raw = swatch::write(&tex, &j.tmpl).map_err(|e| format!("{}: {e}", j.member))?;
            out.insert(j.member, raw);
            progress("textures", i + 1, n);
        }
        Ok(out)
    }
}

/// How each avatar part is drawn.
struct PartMat {
    /// FH2 default driver material it takes its shader and values from.
    like: &'static str,
    skin: bool,
    ao: u8,
    gloss: u8,
    /// See-through: FH2's hair shader, which blends (Body Type Two's finding), the baked alpha kept.
    hair: bool,
}

fn mat_for(p: &APart) -> PartMat {
    if p.transparent {
        return PartMat {
            like: "Hair",
            skin: false,
            ao: 0,
            gloss: 80,
            hair: true,
        };
    }
    if p.shader == "head" {
        return PartMat {
            like: "Head",
            skin: true,
            ao: AO_FACE,
            gloss: 60,
            hair: false,
        };
    }
    match p.mask {
        2 => PartMat {
            like: "BodySkin",
            skin: true,
            ao: AO_BODY,
            gloss: 60,
            hair: false,
        },
        4 => PartMat {
            like: "Body",
            skin: false,
            ao: AO_BODY,
            gloss: 40,
            hair: false,
        },
        _ => PartMat {
            like: "Body",
            skin: false,
            ao: AO_BODY,
            gloss: 12,
            hair: false,
        },
    }
}

struct BuiltMats {
    blobs: Vec<Blob>,
    /// TRef: crc32 of every texture path, lower case.
    refs: Vec<u32>,
    /// Per avatar part: its material's index.
    of: Vec<usize>,
}

fn id_meta(i: i32) -> Meta {
    Meta::new("Id  ", (i as u32).to_le_bytes().to_vec())
}

fn build_materials(av: &Avatar, tex: &mut TexSet, dflt: &Bundle) -> Result<BuiltMats, String> {
    let nrml = tex.flat("avatar_flat_nrml", [128, 128, 0, 255], BC5_UNORM, "nrml");
    let mut out = BuiltMats {
        blobs: Vec::new(),
        refs: Vec::new(),
        of: Vec::new(),
    };
    fn add_ref(refs: &mut Vec<u32>, p: &str) {
        let c = crc32fast::hash(p.to_lowercase().as_bytes());
        if !refs.contains(&c) {
            refs.push(c);
        }
    }
    let last_mat = |name: &str| dflt.of("MatI").filter(|b| b.name() == name).last().cloned();
    let mut band_index: HashMap<String, usize> = HashMap::new();
    for (k, p) in av.parts.iter().enumerate() {
        if !p.band.is_empty() {
            // a Horizon wristband keeps FH2's own material (and its textures in the game's library)
            if let Some(&i) = band_index.get(&p.band) {
                out.of.push(i);
                continue;
            }
            let src = last_mat(&p.band).ok_or_else(|| format!("default driver has no {} material", p.band))?;
            if let Ok(inner) = Bundle::parse(&src.data) {
                if let Some(mp) = inner.first("MTPR") {
                    if let Ok(ps) = mtpr::parse(&mp.data) {
                        for q in ps.iter().filter(|q| q.typ == 6) {
                            add_ref(&mut out.refs, &q.path);
                        }
                    }
                }
            }
            let id = out.blobs.len();
            band_index.insert(p.band.clone(), id);
            out.of.push(id);
            out.blobs.push(Blob::new(
                "MatI",
                src.major,
                src.minor,
                vec![Meta::new("Name", p.band.as_bytes().to_vec()), id_meta(id as i32)],
                src.data.clone(),
            ));
            continue;
        }
        let pm = mat_for(p);
        let tmpl = last_mat(pm.like).ok_or_else(|| format!("default driver has no {} material", pm.like))?;
        let (w, h) = (p.tex.w, p.tex.h);
        let mut rgba = p.tex.px.clone();
        if !pm.hair {
            for i in (3..rgba.len()).step_by(4) {
                rgba[i] = pm.ao;
            }
        }
        let stem = format!("avatar_{k:02}_{}", stem_of(&p.name));
        let diff = tex.add(&format!("{stem}_diff"), rgba, w, h, BC7_SRGB, "diff");
        let glos = tex.flat(
            &format!("avatar_gloss_{}", pm.gloss),
            [pm.gloss, pm.gloss, pm.gloss, 255],
            BC4_UNORM,
            "mask",
        );
        let inner = Bundle::parse(&tmpl.data)?;
        let mp = inner.first("MTPR").ok_or("material without MTPR")?;
        let mut ps = mtpr::parse(&mp.data)?;
        for q in ps.iter_mut() {
            if q.typ != 6 {
                continue;
            }
            let nm = q.name;
            if pm.hair && nm == P_HAIR_DIFF {
                q.path = diff.clone();
            } else if pm.hair && (nm == P_HAIR_GLOS1 || nm == P_HAIR_GLOS2 || nm == P_HAIR_GLOS3) {
                q.path = glos.clone();
            } else if pm.hair {
                // the hair shader's ambient occlusion map stays FH2's own
            } else if (pm.skin && nm == P_SKIN_DIFF) || (!pm.skin && nm == P_CLOTH_DIFF) {
                q.path = diff.clone();
            } else if (pm.skin && (nm == P_SKIN_NRML || nm == P_SKIN_NRML2)) || (!pm.skin && nm == P_CLOTH_NRML) {
                q.path = nrml.clone();
            } else if (pm.skin && nm == P_SKIN_GLOS) || (!pm.skin && nm == P_CLOTH_GLOS) {
                q.path = glos.clone();
            } else if pm.skin && nm == P_SKIN_HIGT {
                q.path = FLAT_BLACK.into();
            }
            add_ref(&mut out.refs, &q.path);
        }
        let blobs: Vec<Blob> = inner
            .blobs
            .iter()
            .map(|ib| {
                Blob::new(
                    &ib.tag,
                    ib.major,
                    ib.minor,
                    ib.meta.clone(),
                    if ib.tag == "MTPR" { mtpr::serialize(&ps) } else { ib.data.clone() },
                )
            })
            .collect();
        let data = Bundle {
            major: inner.major,
            minor: inner.minor,
            align: inner.align,
            blobs,
        }
        .serialize();
        let id = out.blobs.len();
        out.of.push(id);
        out.blobs.push(Blob::new(
            "MatI",
            tmpl.major,
            tmpl.minor,
            vec![
                Meta::new("Name", format!("Avatar_{k:02}_{}", stem_of(&p.name)).into_bytes()),
                id_meta(id as i32),
            ],
            data,
        ));
    }
    Ok(out)
}

/// Per-vertex tangents from the UVs (the normal maps are flat, so only their validity matters).
fn tangents(p: &APart) -> Vec<[f64; 4]> {
    let n = p.p.len();
    let mut acc = vec![V3::ZERO; n];
    let mut bit = vec![V3::ZERO; n];
    for t in &p.tris {
        let (a, b, c) = (p.p[t[0]], p.p[t[1]], p.p[t[2]]);
        let (ua, ub, uc) = (p.uv[t[0]], p.uv[t[1]], p.uv[t[2]]);
        let (e1, e2) = (b - a, c - a);
        let (du1, dv1, du2, dv2) = (ub[0] - ua[0], ub[1] - ua[1], uc[0] - ua[0], uc[1] - ua[1]);
        let r = du1 * dv2 - du2 * dv1;
        if r.abs() < 1e-12 {
            continue;
        }
        let tg = (e1 * dv2 - e2 * dv1) * (1.0 / r);
        let bt = (e2 * du1 - e1 * du2) * (1.0 / r);
        for &i in t {
            acc[i] = acc[i] + tg;
            bit[i] = bit[i] + bt;
        }
    }
    (0..n)
        .map(|i| {
            let nn = p.n[i].norm();
            let mut tg = acc[i] - nn * nn.dot(acc[i]);
            if tg.len() < 1e-9 {
                tg = V3::new(1.0, 0.0, 0.0) - nn * nn[0];
                if tg.len() < 1e-6 {
                    tg = V3::new(0.0, 0.0, 1.0) - nn * nn[2];
                }
            }
            let tg = tg.norm();
            let wsign = if nn.cross(tg).dot(bit[i]) < 0.0 { -1.0 } else { 1.0 };
            [tg[0], tg[1], tg[2], wsign]
        })
        .collect()
}

fn put_f16(b: &mut [u8], v: f64) {
    b[..2].copy_from_slice(&to_f16(v).to_le_bytes());
}

struct MeshOut {
    name: String,
    mat: usize,
    lod: u16,
    lmin: i8,
    lmax: i8,
    start: u32,
    count: u32,
    nv: u32,
    bbox: [f32; 6],
    uv: [f32; 4],
    no_shadow: bool,
    flags: u8,
}

/// The driver.modelbin of the avatar on one rig.
fn build_model(rb: &RigBuild, mats: &BuiltMats, stig: &Bundle) -> Result<Vec<u8>, String> {
    let av = rb.av;
    let mut blobs: Vec<Blob> = Vec::new();
    // Skel (FH2 layout, 0.0): the rig's own modelbin bones, the mesh bones at our binds, the others where they were
    let mut orig: Vec<[f64; 16]> = Vec::with_capacity(rb.mskel.len());
    for b in &rb.mskel {
        let mut l = [0f64; 16];
        for k in 0..16 {
            l[k] = b.m[k] as f64;
        }
        orig.push(if b.parent >= 0 { mul4(&l, &orig[b.parent as usize]) } else { l });
    }
    let mut world = orig.clone();
    for m in &rb.mesh {
        world[m.skel] = m.bind;
    }
    let mut sk = Vec::new();
    sk.extend_from_slice(&(rb.mskel.len() as u16).to_le_bytes());
    for (i, b) in rb.mskel.iter().enumerate() {
        let l = if b.parent >= 0 {
            mul4(&world[i], &inv4(&world[b.parent as usize]))
        } else {
            world[i]
        };
        sk.extend_from_slice(&(b.name.len() as u32).to_le_bytes());
        sk.extend_from_slice(b.name.as_bytes());
        for v in [b.parent, b.first_child, b.next] {
            sk.extend_from_slice(&v.to_le_bytes());
        }
        for v in l {
            sk.extend_from_slice(&(v as f32).to_bits().to_le_bytes());
        }
    }
    let sb = stig.first("Skel").ok_or("stig modelbin: no Skel")?;
    blobs.push(Blob::new("Skel", sb.major, sb.minor, Vec::new(), sk));
    blobs.extend(mats.blobs.iter().cloned());
    // geometry: one vertex and index buffer for every part
    let (mut posb, mut attr, mut skin) = (Vec::new(), Vec::new(), Vec::new());
    let mut idx: Vec<u32> = Vec::new();
    let mut meshes: Vec<MeshOut> = Vec::new();
    let mut vbase = 0u32;
    let (mut lo, mut hi) = (V3::new(1e9, 1e9, 1e9), V3::new(-1e9, -1e9, -1e9));
    for (k, p) in av.parts.iter().enumerate() {
        let tg = tangents(p);
        let (mut ulo, mut uhi) = ([1e9f64, 1e9], [-1e9f64, -1e9]);
        for uv in &p.uv {
            for c in 0..2 {
                ulo[c] = gmin(ulo[c], uv[c]);
                uhi[c] = gmax(uhi[c], uv[c]);
            }
        }
        let mut sc = [1.0f64, 1.0];
        for c in 0..2 {
            if uhi[c] - ulo[c] > 1e-6 {
                sc[c] = uhi[c] - ulo[c];
            }
        }
        let (mut plo, mut phi) = (V3::new(1e9, 1e9, 1e9), V3::new(-1e9, -1e9, -1e9));
        for (v, x) in p.p.iter().enumerate() {
            for c in 0..3 {
                plo[c] = gmin(plo[c], x[c]);
                phi[c] = gmax(phi[c], x[c]);
                posb.extend_from_slice(&(x[c] as f32).to_bits().to_le_bytes());
            }
            let mut a = [0u8; 28];
            let nn = p.n[v].norm();
            put_f16(&mut a[0..], nn[0]);
            put_f16(&mut a[2..], nn[1]);
            put_f16(&mut a[4..], nn[2]);
            put_f16(&mut a[6..], 0.0);
            for c in 0..2 {
                let q = ((p.uv[v][c] - ulo[c]) / sc[c] * 65535.0).round();
                a[8 + 2 * c..10 + 2 * c].copy_from_slice(&(gmax(0.0, gmin(65535.0, q)) as u16).to_le_bytes());
            }
            for c in 0..4 {
                put_f16(&mut a[16 + 2 * c..], tg[v][c]);
            }
            a[24..28].copy_from_slice(&[255, 255, 255, 255]);
            attr.extend_from_slice(&a);
            // weights to mesh bones (avatar bones sharing a mesh bone add up)
            let (mut js, mut ws) = ([0usize; 4], [0f64; 4]);
            let mut nj = 0;
            let mut tw = 0.0;
            for c in 0..4 {
                let w = p.w[v][c];
                if w <= 0.0 {
                    continue;
                }
                let j = rb.mesh[rb.skin_to[p.j[v][c]] as usize].skel;
                let mut found = false;
                for q in 0..nj {
                    if js[q] == j {
                        ws[q] += w;
                        found = true;
                    }
                }
                if !found {
                    js[nj] = j;
                    ws[nj] = w;
                    nj += 1;
                }
                tw += w;
            }
            let mut s = [0u8; 16];
            for c in 0..4 {
                let w = if c < nj && tw > 0.0 { ws[c] / tw } else { 0.0 };
                put_f16(&mut s[4 * c..], w);
                put_f16(&mut s[4 * c + 2..], js[c] as f64);
            }
            skin.extend_from_slice(&s);
        }
        let start = idx.len() as u32;
        for t in &p.tris {
            idx.extend_from_slice(&[vbase + t[0] as u32, vbase + t[1] as u32, vbase + t[2] as u32]);
        }
        for c in 0..3 {
            lo[c] = gmin(lo[c], plo[c]);
            hi[c] = gmax(hi[c], phi[c]);
        }
        let flags = if mat_for(p).hair { 0x38 } else { 0x11 }; // 0x38 as FH2's own hair meshes
        let mo = MeshOut {
            name: String::new(),
            mat: mats.of[k],
            lod: 0,
            lmin: 0,
            lmax: 0,
            start,
            count: (p.tris.len() * 3) as u32,
            nv: p.p.len() as u32,
            bbox: [plo[0] as f32, plo[1] as f32, plo[2] as f32, phi[0] as f32, phi[1] as f32, phi[2] as f32],
            uv: [ulo[0] as f32, sc[0] as f32, ulo[1] as f32, sc[1] as f32],
            no_shadow: false,
            flags,
        };
        let base = format!("Avatar_{k:02}_{}", stem_of(&p.name));
        let with = |name: String, lod: u16, lmin: i8, lmax: i8, no_shadow: bool| MeshOut {
            name,
            lod,
            lmin,
            lmax,
            no_shadow,
            ..mo
        };
        if !p.band.is_empty() {
            // a Horizon wristband: the default driver's mesh name (the game shows the level's band by it), no shadow
            if p.band_lod & 1 != 0 {
                meshes.push(with(p.name.clone(), 1, -1, -1, true));
            } else {
                for l in 0..3 {
                    meshes.push(with(p.name.clone(), 1 << (l + 1), l as i8, l as i8, true));
                }
            }
            vbase += p.p.len() as u32;
            continue;
        }
        if !head_mask(p.mask) {
            // the cockpit set (LODS): what the in-car camera sees, everything but the head, hair and headwear
            meshes.push(with(format!("{base}_LODS"), 1, -1, -1, false));
        }
        for l in 0..3 {
            meshes.push(with(format!("{base}_LOD{l}"), 1 << (l + 1), l as i8, l as i8, false));
        }
        vbase += p.p.len() as u32;
    }
    let mut pad = [0u8; 13];
    if let Ok(em) = EModel::load(&stig.serialize()) {
        if let Some(m0) = em.meshes.first() {
            pad = m0.pad;
        }
    }
    // byte 2: 32-bit indices (FH2 sizes indices by this, not by IndB's format: Body Type Two, seen in game)
    pad[2] = 1;
    let mut lod_union = 0u16;
    let mut n_mesh = 0u16;
    for m in &meshes {
        lod_union |= m.lod;
        for shadow in 0..2 {
            if shadow == 1 && m.no_shadow {
                break;
            }
            let mut fm = FMesh {
                material: m.mat as i16,
                lod_mask: m.lod,
                lod_min: m.lmin,
                lod_max: m.lmax,
                flags: m.flags,
                influences: 4,
                pad,
                face_start: m.start,
                index_count: m.count,
                tri_count: m.count / 3,
                unk_f: 0.7,
                num_verts: m.nv,
                vlay: 0,
                streams: vec![[-1, 0, 12, 0], [0, 1, 28, 0]],
                morph: -1,
                skin: 0,
                ..Default::default()
            };
            let mut name = m.name.clone();
            if shadow == 1 {
                fm.material = -1;
                fm.flags = 0x09;
                fm.num_verts = 0;
                fm.vlay = 1;
                fm.streams = vec![[-1, 0, 12, 0]];
                name = "Shadow".into();
            }
            let u = m.uv;
            fm.uv = [
                u[0], u[1], u[2], u[3], 0.0, 1.0, 0.0, 1.0, u[0], u[1], u[2], u[3], 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0,
            ];
            let bb: Vec<u8> = m.bbox.iter().flat_map(|v| v.to_bits().to_le_bytes()).collect();
            blobs.push(Blob::new(
                "Mesh",
                1,
                7,
                vec![Meta::new("Name", name.into_bytes()), Meta::new("BBox", bb)],
                fm.bytes(),
            ));
            n_mesh += 1;
        }
    }
    let ib: Vec<u8> = idx.iter().flat_map(|v| v.to_le_bytes()).collect();
    let nv = vbase;
    blobs.push(Blob::new("IndB", 1, 0, vec![id_meta(0)], Buf::new(4, 1, 42, ib).bytes()));
    let (mut vl_main, mut vl_pos) = (None, None);
    for bl in stig.of("VLay") {
        match bl.ident() {
            Some(1) => vl_main = Some(bl),
            Some(-1) => vl_pos = Some(bl),
            _ => {}
        }
    }
    let (Some(vm), Some(vp)) = (vl_main, vl_pos) else {
        return Err("stig modelbin: vertex layouts 1 and -1 not found".into());
    };
    blobs.push(Blob::new("VLay", vm.major, vm.minor, vec![id_meta(0)], vm.data.clone()));
    blobs.push(Blob::new("VLay", vp.major, vp.minor, vec![id_meta(-1)], vp.data.clone()));
    let _ = nv;
    blobs.push(Blob::new("VerB", 1, 0, vec![id_meta(-1)], Buf::new(12, 1, 6, posb).bytes()));
    blobs.push(Blob::new("VerB", 1, 0, vec![id_meta(0)], Buf::new(28, 5, 10, attr).bytes()));
    blobs.push(Blob::new("Skin", 1, 0, vec![id_meta(0)], Buf::new(16, 4, 34, skin).bytes()));
    let mut modl = vec![0u8; 14];
    modl[0..2].copy_from_slice(&n_mesh.to_le_bytes());
    modl[2..4].copy_from_slice(&4u16.to_le_bytes());
    modl[4..6].copy_from_slice(&2u16.to_le_bytes());
    modl[6..8].copy_from_slice(&(mats.blobs.len() as u16).to_le_bytes());
    modl[8..12].copy_from_slice(&[1, 2, 0xff, 0]);
    modl[12..14].copy_from_slice(&lod_union.to_le_bytes());
    let mut bb = Vec::with_capacity(24);
    for c in 0..3 {
        bb.extend_from_slice(&(lo[c] as f32).to_bits().to_le_bytes());
    }
    for c in 0..3 {
        bb.extend_from_slice(&(hi[c] as f32).to_bits().to_le_bytes());
    }
    let mut tref = (mats.refs.len() as u32).to_le_bytes().to_vec();
    for r in &mats.refs {
        tref.extend_from_slice(&r.to_le_bytes());
    }
    let mb = stig.first("Modl").ok_or("stig modelbin: no Modl")?;
    blobs.push(Blob::new(
        "Modl",
        mb.major,
        mb.minor,
        vec![Meta::new("BBox", bb), Meta::new("TRef", tref)],
        modl,
    ));
    Ok(Bundle {
        major: 1,
        minor: 0,
        align: 4,
        blobs,
    }
    .serialize())
}

/// The rig's driver.gr2 with our binds and its marker bone, checked by reading it back.
fn rig_gr2(rb: &RigBuild) -> Result<Vec<u8>, String> {
    let raw = zipr::read_member(&rb.src.zip, "driver.gr2")?;
    let mut p = Gr2Patch::new(&raw)?;
    let bones = p.bones();
    if bones.len() != rb.gr.names.len() {
        return Err(format!("driver.gr2: {} bones, expected {}", bones.len(), rb.gr.names.len()));
    }
    for m in &rb.mesh {
        let b = &bones[m.gran];
        if b.str("Name") != m.name {
            return Err(format!("driver.gr2 bone {} is {}, not {}", m.gran, b.str("Name"), m.name));
        }
        p.set_inverse_world(b, &inv4(&m.bind))?;
    }
    let n = p.rename(&rb.src.mark_from, &rb.src.mark_to)?;
    if n == 0 {
        return Err(format!("driver.gr2: marker bone {} not found", rb.src.mark_from));
    }
    let out = p.bytes();
    // read back: the binds and the marker as written (avd also ran FH2's own Granny reader on it under emulation;
    // the file is byte-identical to avd's, which that reader accepts: verify.rs)
    let g = Gr2::open(&out)?;
    if skeleton_of(&g.root())?.index(&rb.src.mark_to) < 0 {
        return Err("driver.gr2: marker not readable after patching".into());
    }
    Ok(out)
}

/// What a build makes, in memory: package files by path (relative to the package folder) and the two lists.
pub struct Built {
    pub files: BTreeMap<String, Vec<u8>>,
    pub cars: String,
    pub rig: String,
    pub table: CarTable,
    pub textures: usize,
}

/// The whole package for `av` (the avatar as exported, before merge/scale/wristband).
pub fn build(g: &Games, av: Avatar, source: &str, progress: Progress) -> Result<Built, String> {
    let fh2d = g.fh2_drivers();
    let dmodel = zipr::read_member(fh2d.join("default.zip"), "driver.modelbin")?;
    let av = av.for_package(&dmodel)?;
    let dflt = Bundle::parse(&dmodel)?;
    let stig = Bundle::parse(&zipr::read_member(fh2d.join("stig.zip"), "driver.modelbin")?)?;
    let mut tex = TexSet::new(g)?;
    let mats = build_materials(&av, &mut tex, &dflt)?;
    let has_fh3 = g.fh3.is_some();
    let rs = RigBuild::new(&av, RigSrc::of("s", g)?)?;
    let rf = if has_fh3 { Some(RigBuild::new(&av, RigSrc::of("f", g)?)?) } else { None };
    let table = build_car_table(g, rf.as_ref(), &rs, &[], progress)?;
    let textures = tex.encode(progress)?;
    let n_tex = textures.len();
    let mut files = BTreeMap::new();
    let mut rig_text = format!("# AvatarDriver.rig: the avatar's skeleton on each rig (avd build, from {source})\n");
    for rb in std::iter::once(&rs).chain(rf.as_ref()) {
        let model = build_model(rb, &mats, &stig)?;
        let gr2 = rig_gr2(rb)?;
        let gsf = zipr::read_member(&rb.src.zip, "driver.gsf")?;
        let mut z: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        z.insert("driver.modelbin".into(), model);
        z.insert("driver.gr2".into(), gr2);
        z.insert("driver.gsf".into(), gsf);
        let name = if rb.src.kind == "f" {
            format!("{MEDIA_NAME}F")
        } else {
            MEDIA_NAME.to_string()
        };
        if rb.src.kind == "s" {
            for (k, v) in &textures {
                z.insert(k.clone(), v.clone());
            }
        }
        let bytes = zipw::zip_bytes(&z)?;
        zipw::check(&bytes)?;
        files.insert(format!("media/drivers/{name}.zip"), bytes);
        rb.write_rig(&mut rig_text);
    }
    if has_fh3 {
        let mut pack: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for (set, fs) in &table.sets {
            if !table.rows.iter().any(|r| &r.set == set && r.err.is_empty()) {
                continue;
            }
            for (n, b) in fs.iter() {
                pack.insert(format!("{set}/{n}"), b.clone());
            }
        }
        let bytes = zipw::zip_bytes(&pack)?;
        zipw::check(&bytes)?;
        files.insert(format!("media/drivers/{ANIM_ZIP}"), bytes);
    }
    let mut cars = format!(
        "# AvatarDriver.cars (avd build): the driver, then per car its FH3 female set (- = the Stig rig with FH2's own\n# animations), seat offset y and z (m) and arm stretch\ndriver {MEDIA_NAME}\n"
    );
    table.write_cars(&mut cars);
    files.insert("mod.json".into(), manifest_json().into_bytes());
    files.insert("database.json".into(), database_json(DRIVER_ID).into_bytes());
    Ok(Built {
        files,
        cars,
        rig: rig_text,
        table,
        textures: n_tex,
    })
}

/// mod.json as Go's json.MarshalIndent(map, "", "  ") wrote it (keys sorted).
pub fn manifest_json() -> String {
    "{\n  \"author\": \"local build\",\n  \"database\": \"database.json\",\n  \"dependencies\": [],\n  \"description\": \"An Xbox 360 avatar as the Player Character, on FH3's female and FH2's own in-car animations.\",\n  \"format_version\": 1,\n  \"id\": \"local-avatardriver\",\n  \"media\": \"media\",\n  \"name\": \"Avatar Driver\",\n  \"version\": \"1.0.0\"\n}".to_string()
}

/// database.json: the DriverModels row Extra Options adds (its Id what the Player Character option stores).
pub fn database_json(id: i64) -> String {
    format!(
        "{{\n  \"format_version\": 2,\n  \"policy\": {{\n    \"id_conflicts\": \"nearest\",\n    \"update_conflicts\": \"last_wins\"\n  }},\n  \"tables\": {{\n    \"DriverModels\": {{\n      \"insert\": [\n        {{\n          \"Id\": {id},\n          \"MediaName\": \"{MEDIA_NAME}\"\n        }}\n      ],\n      \"key\": [\n        \"Id\"\n      ]\n    }}\n  }},\n  \"target\": {{\n    \"base_sha256\": \"{GAME_DB_SHA}\",\n    \"database\": \"media/stripped/gamedbRC.slt\"\n  }}\n}}"
    )
}

/// The built package written to a folder (`out`, replaced): the package files and, beside them, the two lists.
pub fn write_dir(b: &Built, out: &Path) -> Result<(), String> {
    if out.exists() {
        std::fs::remove_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    }
    for (rel, data) in &b.files {
        let p = out.join(rel);
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        std::fs::write(&p, data).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    std::fs::write(out.join(CAR_LIST), &b.cars).map_err(|e| e.to_string())?;
    std::fs::write(out.join(RIG_LIST), &b.rig).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn summary(b: &Built) -> String {
    let mut s = String::new();
    let _ = write!(
        s,
        "{} textures, {} animation sets, {} cars",
        b.textures,
        b.table.sets.len(),
        b.table.rows.len()
    );
    s
}

impl Built {
    /// A package written by write_dir, read back (without its car table).
    pub fn from_dir(dir: &Path) -> Result<Built, String> {
        let mut files = BTreeMap::new();
        fn walk(root: &Path, d: &Path, out: &mut BTreeMap<String, Vec<u8>>) -> Result<(), String> {
            for e in std::fs::read_dir(d).map_err(|e| format!("{}: {e}", d.display()))?.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(root, &p, out)?;
                } else {
                    let rel = p
                        .strip_prefix(root)
                        .unwrap()
                        .components()
                        .map(|c| c.as_os_str().to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                        .join("/");
                    if rel != CAR_LIST && rel != RIG_LIST {
                        out.insert(rel, std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?);
                    }
                }
            }
            Ok(())
        }
        walk(dir, dir, &mut files)?;
        let read = |n: &str| std::fs::read_to_string(dir.join(n)).map_err(|e| format!("{n}: {e}"));
        let textures = files.keys().filter(|k| k.ends_with(".swatchbin")).count();
        Ok(Built {
            files,
            cars: read(CAR_LIST)?,
            rig: read(RIG_LIST)?,
            table: CarTable {
                rows: Vec::new(),
                sets: HashMap::new(),
            },
            textures,
        })
    }
}

/// Every texture the build makes from `av` (the avatar as exported): its zip member, the RGBA8 it is encoded from,
/// its size and format; for the checks.
pub fn texture_sources(g: &Games, av: Avatar) -> Result<Vec<(String, Vec<u8>, usize, usize, u32)>, String> {
    let dmodel = zipr::read_member(g.fh2_drivers().join("default.zip"), "driver.modelbin")?;
    let av = av.for_package(&dmodel)?;
    let dflt = Bundle::parse(&dmodel)?;
    let mut tex = TexSet::new(g)?;
    build_materials(&av, &mut tex, &dflt)?;
    Ok(tex.jobs.into_iter().map(|j| (j.member, j.rgba, j.w, j.h, j.fmt)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texture_names_are_avds() {
        // as avd named them in its builds (Avatar.zip of preset 00)
        assert_eq!(guid_of("avatar_flat_nrml").1, "ce720175-8392-5e72-81d0-b50a9f6299a6");
        assert_eq!(guid_of("avatar_00_malebody_diff").1, "ee94ddbf-c9d2-53bd-8eee-7a9ff589a184");
        assert_eq!(stem_of("Boot Cut Jeans"), "boot_cut_jeans");
        assert_eq!(stem_of("  Retro--Digital Watch!"), "retro_digital_watch");
        assert_eq!(tex_game("Textures/A_b.swatchbin"), r"Game:\Media\drivers\avatar\textures\a_b.swatchbin");
    }

    #[test]
    fn the_manifests_are_avds() {
        // avd build's mod.json and database.json (Go's json.MarshalIndent), byte for byte
        assert_eq!(manifest_json().len(), 317);
        assert_eq!(database_json(DRIVER_ID).len(), 445);
        assert!(database_json(15).contains("\"Id\": 15,"));
    }
}
