//! What the editor loads from the dump on this PC: the stock asset pack, XAM's skeleton, and from
//! AvatarEditor.xex its string table, colour palettes, body-size steps, scene art and its own animations.

use encore_avatar::{anim, skeleton, strb, toc};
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
    /// ffmpeg (decodes the editor's XMA sounds once) and the folder the decoded sounds are kept in.
    pub ffmpeg: PathBuf,
    pub sounds: PathBuf,
    /// Encore's 360 pack (the dashboard's button legend pictures).
    pub x360pack: PathBuf,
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
            ffmpeg: get("--ffmpeg").unwrap_or_else(|| PathBuf::from(r"S:\DevCache\tools\ffmpeg\ffmpeg.exe")),
            sounds: get("--sounds").unwrap_or_else(|| PathBuf::from(r"S:\DevCache\avatar-pack\sounds")),
            x360pack: get("--x360pack").unwrap_or_else(|| PathBuf::from(r"S:\DevCache\x360pack")),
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
    /// The face track (anim::Face): mouth, eyebrow side 0, eyebrow side 1, eye side 0, eye side 1 per frame.
    pub faces: Vec<[u8; 5]>,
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
            .map(|f| ts.frame(section, f).into_iter().map(|c| (c[0], skeleton::exp(c[1]))).collect())
            .collect();
        let faces = match anim::section4(data, &a.header) {
            Some(s4) => {
                let f = anim::face(s4);
                (0..f.frames).map(|i| f.at(s4, i).unwrap_or([0; 5]).map(|v| v.min(255) as u8)).collect()
            }
            None => Vec::new(),
        };
        Ok(Clip {
            name: name.to_string(),
            fps,
            frames,
            faces,
        })
    }

    /// The face at `t` (a track's time, already wrapped or clamped as it plays): the frame trunc(t x fps), no
    /// blending between frames (the library's state[4], 0x921486c0). Zeros without a face track.
    pub fn face(&self, t: f32) -> [u8; 5] {
        if self.faces.is_empty() {
            return [0; 5];
        }
        let f = ((t.max(0.0) * self.fps) as usize).min(self.faces.len() - 1);
        self.faces[f]
    }

    /// The library's length of an animation: (frames - 1) / fps, where a non-looping one holds its last frame and a
    /// looping one wraps (the track advance at 0x92143260).
    pub fn duration(&self) -> f32 {
        (self.frames.len().max(2) - 1) as f32 / self.fps
    }

    /// The pose at `t` seconds (clamped to the last frame), frames blended linearly.
    pub fn pose(&self, t: f32) -> Pose {
        let f = (t * self.fps).max(0.0);
        let i = (f as usize).min(self.frames.len() - 1);
        let j = (i + 1).min(self.frames.len() - 1);
        blend(&self.frames[i], &self.frames[j], f - i as f32)
    }
}

/// Per bone, as the avatar library blends keyframes and tracks (0x921479e0): translations lerped, rotations
/// slerped along the shorter arc, XNA Math's way - linear weights once the two are within 2^-16 of each other,
/// no renormalisation.
pub fn blend(a: &Pose, b: &Pose, t: f32) -> Pose {
    let t = t.clamp(0.0, 1.0);
    a.iter()
        .zip(b)
        .map(|(&(ta, ra), &(tb, rb))| {
            let mut cos = ra[0] * rb[0] + ra[1] * rb[1] + ra[2] * rb[2] + ra[3] * rb[3];
            let sign = if cos < 0.0 { -1.0 } else { 1.0 };
            cos *= sign;
            let (s0, s1) = if cos < 1.0 - 1.0 / 65536.0 {
                let sin = (1.0 - cos * cos).max(0.0).sqrt();
                let omega = sin.atan2(cos);
                (((1.0 - t) * omega).sin() / sin, (t * omega).sin() / sin)
            } else {
                (1.0 - t, t)
            };
            let q = [0, 1, 2, 3].map(|k| ra[k] * s0 + rb[k] * s1 * sign);
            ([0, 1, 2].map(|k| ta[k] + (tb[k] - ta[k]) * t), q)
        })
        .collect()
}

pub struct Data {
    /// The editor's picture table (0x92002558, 193 entries walked by 0x920b4e20): a name, the file it is loaded
    /// from, and whether shader_unselected_icons is run over it (the "_unselected" pictures are made this way).
    pub pictures: HashMap<String, (String, bool)>,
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
    /// XAM's random avatar generator (XamAvatarGetMetadataRandom), its tables from the XAM image and the pack.
    pub random: encore_avatar::random::Generator,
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

/// The editor's item categories (table 0x92053098, read by FUN_922169e0): an item belongs to the first entry whose
/// required component bits it has and that leaves none outside required | allowed. 0xd tops, 0xe bottoms, 0xf
/// shoes, 0x10 headwear (may also cover hair, glasses, earrings), 0x11 gloves, 0x12 glasses, 0x13 wristwear,
/// 0x14 earrings, 0x15 rings, 0x16 props; face parts 3..0xc.
const CATEGORY_TABLE: [(u32, u32, u32); 22] = [
    (0x1, 0, 0x1),
    (0x2, 0, 0x2),
    (0x8_0000, 0, 0x4),
    (0x10_0000, 0, 0x3),
    (0x20_0000, 0, 0x5),
    (0x2000, 0, 0x7),
    (0x4000, 0, 0x8),
    (0x8000, 0, 0x6),
    (0x1_0000, 0, 0x9),
    (0x4_0000, 0, 0xa),
    (0x2_0000, 0, 0xb),
    (0x4, 0, 0xc),
    (0x8, 0x200, 0xd),
    (0x10, 0, 0xe),
    (0x20, 0, 0xf),
    (0x40, 0x80_0504, 0x10),
    (0x80, 0xa00, 0x11),
    (0x100, 0, 0x12),
    (0x200, 0, 0x13),
    (0x400, 0, 0x14),
    (0x800, 0, 0x15),
    (0x1000, 0, 0x16),
];

/// An item's editor category; anything else made only of body components (bits within 0x800ffc) is a
/// full-body outfit, 0x17.
pub fn category(flags: u32) -> u32 {
    for &(need, allow, cat) in &CATEGORY_TABLE {
        if flags & !(need | allow) == 0 && flags & need == need {
            return cat;
        }
    }
    if flags != 0 && flags & 0xffff_f003 & !0x80_0000 == 0 {
        return 0x17;
    }
    0
}

/// Whether the editor lists an item. The editor keeps what XAM's asset enumeration marks available (flag bit 0
/// of the asset); in the pack that is bit 0 of record byte 6, set on every pickable item and clear on hat hair,
/// hiding templates, guest outfits and the sleep props (my reading of how XAM's flags come from the record).
pub fn listed(raw: &[u8]) -> bool {
    raw[6] & 1 != 0
}

/// Whether an item takes colours (the asset scan at 0x92217960: two or more colour variants, or none and the
/// tinted flag, bit 3 of record byte 6 by the same reading).
pub fn colourable(raw: &[u8]) -> bool {
    let n = raw[7] >> 4;
    n >= 2 || (n == 0 && raw[6] & 8 != 0)
}

fn be32(d: &[u8], o: usize) -> Option<u32> {
    d.get(o..o + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// (pointer, count) pairs at `at` read as arrays of big-endian u32.
fn tables(img: &[u8], at: u32, n: usize) -> Result<Vec<Vec<u32>>, String> {
    let mut out = Vec::new();
    for k in 0..n {
        let o = (at - EDITOR_BASE) as usize + 8 * k;
        let (p, c) = (
            be32(img, o).ok_or("table past the image")?,
            be32(img, o + 4).ok_or("table past the image")?,
        );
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
        let end = b[pos.min(b.len())..]
            .iter()
            .position(|&c| c == 0)
            .map(|e| pos + e)
            .ok_or("string past the end")?;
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
        let sk = xam
            .get(0x81633d98 - 0x815f0000..0x81633d98 - 0x815f0000 + 0x21a)
            .ok_or("XAM image too short for the skeleton")?;
        let bones = skeleton::parse(sk)?;
        let bind = skeleton::bind_positions(&bones);
        let random = encore_avatar::random::Generator::new(&xam, &toc)?;
        let editor = read(&paths.editor)?;
        let palettes = tables(&editor, 0x92051f30, 18)?;
        let pictures = picture_table(&editor);
        let st = tables(&editor, 0x92051a70, 2)?;
        let steps = [
            st[0].iter().map(|&v| f32::from_bits(v)).collect(),
            st[1].iter().map(|&v| f32::from_bits(v)).collect(),
        ];
        let strings = xus(&read(&paths.media.join("Strings.xus"))?)?;
        let mut presets = Vec::new();
        for k in 0..12 {
            let p = paths.presets.join(format!("avatar_metadata{k:02}.bin"));
            if let Ok(m) = std::fs::read(&p) {
                if m.len() == encore_avatar::manifest::SIZE {
                    presets.push(m);
                }
            }
        }
        let mut clips = HashMap::new();
        for e in std::fs::read_dir(&paths.media)
            .map_err(|e| format!("{}: {e}", paths.media.display()))?
            .flatten()
        {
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
            .filter_map(|i| {
                encore_avatar::avatar::stock(&toc, &toc.rec(i).raw[0x9c..0xac])
                    .filter(|a| a.mask == toc.rec(i).flags())
                    .map(|a| a.index)
            })
            .collect();
        Ok(Data {
            toc,
            bones,
            bind,
            strings,
            palettes,
            steps,
            presets,
            random,
            clips,
            companions,
            pictures,
            media: paths.media.clone(),
            paths,
        })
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
                pred(r.flags()) && r.raw[4] & body != 0 && listed(&r.raw) && !self.companions.contains(&i)
            })
            .collect();
        v.sort_by_key(|&i| (self.toc.rec(i).u32(0x98), i));
        v
    }

    /// The record a record names as its companion (+0x9C).
    pub fn companion(&self, index: usize) -> Option<usize> {
        encore_avatar::avatar::stock(&self.toc, &self.toc.rec(index).raw[0x9c..0xac]).map(|a| a.index)
    }

    /// An animation slot of the editor (0x920f7500 fills slots 1..66 from stock records and its own files).
    pub fn slot(&self, n: usize) -> Option<Arc<Clip>> {
        match SLOTS.get(n)? {
            Slot::Rec(r) => self.record_clip(*r),
            Slot::File(f) => self.clips.get(&f.to_lowercase()).cloned(),
            Slot::None => None,
        }
    }

    /// A stock animation record as a clip.
    pub fn record_clip(&self, index: usize) -> Option<Arc<Clip>> {
        let (bo, bs) = self.toc.rec(index).blob();
        let blob = self.toc.d.get(bo as usize..(bo + bs) as usize)?;
        Clip::parse(&self.name(index), blob).ok().map(Arc::new)
    }
}

pub enum Slot {
    None,
    Rec(usize),
    File(&'static str),
}

/// The editor's animation slots as 0x920f7500 fills them (slot n at +4n of the animation set; stock records by
/// their asset ids at 0x920180AC.., the editor's own files by name).
pub const SLOTS: [Slot; 67] = [
    Slot::None,
    Slot::Rec(3),
    Slot::Rec(30),
    Slot::None,
    Slot::None,
    Slot::File("creator_pick_me_intofloat"),
    Slot::File("creator_pick_me_float"),
    Slot::File("creator_pick_me_outoffloat"),
    Slot::Rec(8),
    Slot::File("creator_floating_celebrate"),
    Slot::File("creator_pick_me"),
    Slot::File("closet_examine_shoes"),
    Slot::File("closet_examine_lower_body"),
    Slot::File("closet_examine_upper_body"),
    Slot::File("closet_examine_headgear"),
    Slot::File("closet_spin"),
    Slot::File("closet_spin_mirrored"),
    Slot::File("closet_balance_left_into"),
    Slot::File("closet_balance_left"),
    Slot::File("closet_balance_left_outof"),
    Slot::Rec(4),
    Slot::Rec(5),
    Slot::Rec(39),
    Slot::Rec(42),
    Slot::Rec(43),
    Slot::Rec(6),
    Slot::Rec(7),
    Slot::File("idle_n_look_right"),
    Slot::File("idle_n_look_right_02"),
    Slot::File("idle_n_look_up"),
    Slot::File("idle_n_look_left"),
    Slot::Rec(9),
    Slot::Rec(10),
    Slot::Rec(11),
    Slot::Rec(12),
    Slot::Rec(10),
    Slot::Rec(13),
    Slot::Rec(14),
    Slot::Rec(15),
    Slot::Rec(16),
    Slot::Rec(17),
    Slot::Rec(19),
    Slot::Rec(20),
    Slot::Rec(21),
    Slot::Rec(38),
    Slot::Rec(19),
    Slot::Rec(22),
    Slot::Rec(23),
    Slot::Rec(24),
    Slot::Rec(25),
    Slot::Rec(26),
    Slot::File("idle_n_wave"),
    Slot::File("idle_n_look_up_and_behind"),
    Slot::File("idle_n_wave_offscreen"),
    Slot::File("purchase_n_female_dance"),
    Slot::File("purchase_n_female_hop_clap"),
    Slot::File("purchase_n_male_fist_pump"),
    Slot::File("purchase_n_male_fist_shake"),
    Slot::File("purchase_n_raise_arms"),
    Slot::File("run_on_turn_left"),
    Slot::File("run_on_turn_right"),
    Slot::File("turn_left_run_off"),
    Slot::File("turn_right_run_off"),
    Slot::File("turn_left_cross_to_front"),
    Slot::File("turn_right_cross_to_front"),
    Slot::File("turn_left_cross_to_back"),
    Slot::File("turn_right_cross_to_back"),
];

/// LB's emotes (0x920c8bc0): slots picked at random, on the editor's main screen (state 0x32) from the longer
/// tables, elsewhere from the five emotions. Female 0x92006E20 / 0x92006DCC, male 0x92006D8C / 0x92006D78.
pub const EMOTES_MAIN_F: [usize; 14] = [24, 25, 26, 8, 10, 31, 32, 33, 35, 36, 37, 38, 39, 40];
pub const EMOTES_F: [usize; 5] = [36, 37, 38, 39, 40];
pub const EMOTES_MAIN_M: [usize; 13] = [24, 25, 26, 8, 10, 41, 44, 45, 46, 47, 48, 49, 50];
pub const EMOTES_M: [usize; 5] = [46, 47, 48, 49, 50];

/// The idle slots the editor picks from (0x92006d38 male, 0x92006de0 female, read by 0x920c87e8).
pub const IDLES_M: [usize; 16] = [20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 41, 42, 43, 44, 45];
pub const IDLES_F: [usize; 16] = [20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35];

/// The right stick's look poses ("Animation Creator Look ..." records 28-36): neutral, up, down, left, right,
/// up-left, up-right, down-left, down-right.
pub const LOOKS: [usize; 9] = [30, 32, 28, 29, 31, 35, 36, 33, 34];

/// A big-endian UTF-16 string at an editor address.
fn utf16_at(img: &[u8], at: u32) -> Option<String> {
    let mut o = at.checked_sub(EDITOR_BASE)? as usize;
    let mut s = Vec::new();
    loop {
        let c = u16::from_be_bytes([*img.get(o)?, *img.get(o + 1)?]);
        if c == 0 {
            break;
        }
        s.push(c);
        o += 2;
    }
    String::from_utf16(&s).ok()
}

/// The editor's picture table at 0x92002558: (name, source file, made with shader_unselected_icons) x 193.
fn picture_table(img: &[u8]) -> HashMap<String, (String, bool)> {
    let mut out = HashMap::new();
    for k in 0..193usize {
        let o = (0x9200_2558 - EDITOR_BASE) as usize + 12 * k;
        let (Some(a), Some(b), Some(f)) = (be32(img, o), be32(img, o + 4), be32(img, o + 8)) else {
            break;
        };
        if let (Some(name), Some(src)) = (utf16_at(img, a), utf16_at(img, b)) {
            out.insert(name.to_lowercase(), (src, f != 0));
        }
    }
    out
}

/// The editor's shader_unselected_icons pixel shader (run over pictures by 0x920b49d8): lum = min(0.4 (r + g + b),
/// 1); a pixel not bluish (blue below lum, blended across 0.05) becomes (lum, lum, min(1.3 lum, 1)), a bluish one
/// keeps its blue with red and green at 0.75 lum; alpha stays.
pub fn unselected_icon(rgba: &mut [u8]) {
    for px in rgba.chunks_mut(4) {
        let (r, g, b) = (px[0] as f32 / 255.0, px[1] as f32 / 255.0, px[2] as f32 / 255.0);
        let lum = (0.4 * (r + g + b)).min(1.0);
        let d = b - lum;
        let t = if d.abs() < 0.05 {
            0.5 - 10.0 * d
        } else if d < 0.0 {
            1.0
        } else {
            0.0
        };
        let rg = 0.75 * lum + 0.25 * lum * t;
        let bb = b + ((1.3 * lum).min(1.0) - b) * t;
        px[0] = (rg.clamp(0.0, 1.0) * 255.0).round() as u8;
        px[1] = px[0];
        px[2] = (bb.clamp(0.0, 1.0) * 255.0).round() as u8;
    }
}
