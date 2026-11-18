//! What the editor loads from the dump on this PC: the stock asset pack, XAM's skeleton, and from
//! AvatarEditor.xex its string table, colour palettes, body-size steps, scene art and its own animations.

use avatar_re::{anim, skeleton, strb, toc};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub struct Paths {
    pub pack: PathBuf,
    pub media: PathBuf,
    pub xam: PathBuf,
    pub editor: PathBuf,
    pub presets: PathBuf,
    pub avatar: PathBuf,
}

impl Paths {
    pub fn from_args(args: &[String]) -> Paths {
        let get = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1)).map(PathBuf::from);
        let dump = get("--dump").unwrap_or_else(|| PathBuf::from(r"S:\Forza\Projects\FH2MP\scratch\x17559\all\x"));
        Paths {
            pack: get("--pack").unwrap_or_else(|| PathBuf::from(r"S:\DevCache\avatar-pack\AvatarAssetPack.toc")),
            media: dump.join("AvatarEditor").join("AvatarEditor.xex.MEDIA"),
            xam: dump.join("$flash_xam").join("xam.xex.image"),
            editor: dump.join("AvatarEditor").join("AvatarEditor.xex.image"),
            presets: dump.join("Guide.AvatarMiniCreator").join("Guide.AvatarMiniCreator.xex.avatarmc"),
            avatar: get("--avatar").unwrap_or_else(|| PathBuf::from(r"S:\DevCache\avatar-pack\avatar.bin")),
        }
    }
}

fn read(p: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))
}

/// An animation decoded to (translation offset, rotation) per bone per frame.
pub struct Clip {
    pub name: String,
    pub fps: f32,
    pub frames: Vec<Vec<([f32; 3], skeleton::Quat)>>,
}

pub type Pose = Vec<([f32; 3], skeleton::Quat)>;

impl Clip {
    /// The first animation block (type 1) of an asset.
    pub fn parse(name: &str, blob: &[u8]) -> Result<Clip, String> {
        let s = strb::Strb::open(blob)?;
        let b = s.blocks()?.into_iter().find(|b| b.kind == 1).ok_or("no animation block")?;
        let data = &blob[b.data..b.data + b.len as usize];
        let a = anim::parse(data)?;
        let section = data.get(0x28..0x28 + a.header[6] as usize).ok_or("animation section past the end")?;
        let ts = &a.sets[0];
        let n = ts.first as usize;
        if n == 0 || ts.data_bit + n * ts.frame_bits > section.len() * 8 {
            return Err(format!("{name}: {n} frames do not fit"));
        }
        let fps = f32::from_bits(a.header[1]);
        let fps = if (1.0..=120.0).contains(&fps) { fps } else { 30.0 };
        let frames = (0..n)
            .map(|f| ts.frame(section, f).into_iter().map(|c| (c[0], skeleton::quat(c[1]))).collect())
            .collect();
        Ok(Clip { name: name.to_string(), fps, frames })
    }

    pub fn duration(&self) -> f32 {
        self.frames.len() as f32 / self.fps
    }

    /// The pose at `t` seconds (clamped to the last frame), frames blended linearly.
    pub fn pose(&self, t: f32) -> Pose {
        let f = (t * self.fps).max(0.0);
        let i = (f as usize).min(self.frames.len() - 1);
        let j = (i + 1).min(self.frames.len() - 1);
        blend(&self.frames[i], &self.frames[j], f - i as f32)
    }
}

/// Per bone: translations lerped, rotations normalized-lerped along the shorter arc.
pub fn blend(a: &Pose, b: &Pose, t: f32) -> Pose {
    let t = t.clamp(0.0, 1.0);
    a.iter()
        .zip(b)
        .map(|(&(ta, ra), &(tb, rb))| {
            let d = ra[0] * rb[0] + ra[1] * rb[1] + ra[2] * rb[2] + ra[3] * rb[3];
            let s = if d < 0.0 { -1.0 } else { 1.0 };
            let mut q = [0, 1, 2, 3].map(|k| ra[k] * (1.0 - t) + rb[k] * s * t);
            let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt().max(1e-6);
            q = q.map(|v| v / l);
            ([0, 1, 2].map(|k| ta[k] + (tb[k] - ta[k]) * t), q)
        })
        .collect()
}

pub struct Data {
    pub toc: toc::Toc<'static>,
    pub bones: Vec<skeleton::Bone>,
    pub bind: Vec<[f32; 3]>,
    pub strings: Vec<String>,
    /// The editor's colour tables (AvatarEditor.xex 0x92051F30: 18 pointer/count pairs). 0..8 follow the
    /// manifest's tone order (each colour node of the menu builder 0x920edea8 passes the same number as tone and
    /// table: skin 0, hair 1, lip 2, eye 3, eyebrow 4, eye shadow 5, facial hair 6, facial feature 7).
    pub palettes: Vec<Vec<u32>>,
    /// Body size steps (0x92051A70: two pointer/count pairs, -1 .. 1 in five steps): width, height.
    pub steps: [Vec<f32>; 2],
    pub presets: Vec<Vec<u8>>,
    /// The editor's own animations (MEDIA/*.MsLiveAvatarAsset) by file stem.
    pub clips: HashMap<String, Arc<Clip>>,
    /// Records another record of the same component names as its companion (+0x9C): the "(Hat)" versions of
    /// hairstyles, not offered on their own. (The other pairs: clothes name their hiding template, eyes the
    /// eye shadow shaped for them, props their animation.)
    pub companions: std::collections::HashSet<usize>,
    pub media: PathBuf,
    pub paths: Paths,
}

const EDITOR_BASE: u32 = 0x9200_0000;

fn be32(d: &[u8], o: usize) -> Option<u32> {
    d.get(o..o + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// (pointer, count) pairs at `at` read as arrays of big-endian u32.
fn tables(img: &[u8], at: u32, n: usize) -> Result<Vec<Vec<u32>>, String> {
    let mut out = Vec::new();
    for k in 0..n {
        let o = (at - EDITOR_BASE) as usize + 8 * k;
        let (p, c) = (be32(img, o).ok_or("table past the image")?, be32(img, o + 4).ok_or("table past the image")?);
        if p == 0 {
            out.push(Vec::new());
            continue;
        }
        let po = p.checked_sub(EDITOR_BASE).ok_or("table pointer below the image")? as usize;
        let v: Option<Vec<u32>> = (0..c as usize).map(|i| be32(img, po + 4 * i)).collect();
        out.push(v.ok_or("table entries past the image")?);
    }
    Ok(out)
}

/// The XUIS string table (as Trinculo54's XB360_DASH documents it): "XUIS", count at +10, then
/// null-terminated UTF-8 strings from +12; ids are positions.
fn xus(b: &[u8]) -> Result<Vec<String>, String> {
    if b.get(..4) != Some(b"XUIS") {
        return Err("not an XUIS string table".into());
    }
    let count = b.get(10..12).map(|c| u16::from_be_bytes([c[0], c[1]])).ok_or("short")? as usize;
    let mut pos = 12;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let end = b[pos.min(b.len())..].iter().position(|&c| c == 0).map(|e| pos + e).ok_or("string past the end")?;
        out.push(String::from_utf8_lossy(&b[pos..end]).into_owned());
        pos = end + 1;
    }
    Ok(out)
}

impl Data {
    pub fn load(paths: Paths) -> Result<Data, String> {
        let pack: &'static [u8] = Box::leak(read(&paths.pack)?.into_boxed_slice());
        let toc = toc::Toc::open(pack)?;
        let xam = read(&paths.xam)?;
        let sk = xam.get(0x81633d98 - 0x815f0000..0x81633d98 - 0x815f0000 + 0x21a).ok_or("XAM image too short for the skeleton")?;
        let bones = skeleton::parse(sk)?;
        let bind = skeleton::bind_positions(&bones);
        let editor = read(&paths.editor)?;
        let palettes = tables(&editor, 0x92051f30, 18)?;
        let st = tables(&editor, 0x92051a70, 2)?;
        let steps = [st[0].iter().map(|&v| f32::from_bits(v)).collect(), st[1].iter().map(|&v| f32::from_bits(v)).collect()];
        let strings = xus(&read(&paths.media.join("Strings.xus"))?)?;
        let mut presets = Vec::new();
        for k in 0..12 {
            let p = paths.presets.join(format!("avatar_metadata{k:02}.bin"));
            if let Ok(m) = std::fs::read(&p) {
                if m.len() == avatar_re::manifest::SIZE {
                    presets.push(m);
                }
            }
        }
        let mut clips = HashMap::new();
        for e in std::fs::read_dir(&paths.media).map_err(|e| format!("{}: {e}", paths.media.display()))?.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("MsLiveAvatarAsset") {
                continue;
            }
            let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
            if let Ok(c) = std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| Clip::parse(&stem, &b)) {
                clips.insert(stem.to_lowercase(), Arc::new(c));
            }
        }
        let companions = (0..toc.count)
            .filter_map(|i| avatar_re::avatar::stock(&toc, &toc.rec(i).raw[0x9c..0xac]).filter(|a| a.mask == toc.rec(i).flags()).map(|a| a.index))
            .collect();
        Ok(Data { toc, bones, bind, strings, palettes, steps, presets, clips, companions, media: paths.media.clone(), paths })
    }

    pub fn s(&self, id: u16) -> &str {
        self.strings.get(id as usize).map(|s| s.trim()).unwrap_or("")
    }

    pub fn name(&self, index: usize) -> String {
        self.toc.string(self.toc.rec(index).name_off(1))
    }

    /// Records whose component mask passes `pred`, for a body type (1 male, 2 female), in the pack's grouping
    /// order (+0x98, then record order).
    pub fn items(&self, pred: fn(u32) -> bool, body: u8) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.toc.count)
            .filter(|&i| {
                let r = self.toc.rec(i);
                pred(r.flags()) && r.raw[4] & body != 0 && !self.companions.contains(&i)
            })
            .collect();
        v.sort_by_key(|&i| (self.toc.rec(i).u32(0x98), i));
        v
    }

    /// The record a record names as its companion (+0x9C).
    pub fn companion(&self, index: usize) -> Option<usize> {
        avatar_re::avatar::stock(&self.toc, &self.toc.rec(index).raw[0x9c..0xac]).map(|a| a.index)
    }

    /// A stock animation record as a clip.
    pub fn record_clip(&self, index: usize) -> Option<Arc<Clip>> {
        let (bo, bs) = self.toc.rec(index).blob();
        let blob = self.toc.d.get(bo as usize..(bo + bs) as usize)?;
        Clip::parse(&self.name(index), blob).ok().map(Arc::new)
    }
}
