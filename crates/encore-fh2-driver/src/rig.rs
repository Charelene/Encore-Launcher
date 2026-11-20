//! The avatar skinned straight onto a rig FH2 animates (FH3's female rig, or the Stig's), with bind poses of ours,
//! and what AvatarDriver.dll does to each sampled pose (mod/src/avrig.c is held to the same reference by
//! mod/tests/frame_test.c). The avatar's 71 bones against FH2's and FH3's female rigs (the bone map; partners are
//! avd's reading, by place in the hierarchy and bind position). A port of avd/rig.go, avd/rigmap.go and the route (b)
//! half of avd/retarget.go; bone names from Microsoft's XNA Game Studio 4.0 documentation (AvatarBone enumeration).

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::PathBuf;

use crate::anim::{Skel, skeleton_of};
use crate::avatar::Avatar;
use crate::granny::Gr2;
use crate::math::{IDENT3, M3, M4, V3, col_to_row, gmax, gmin, inv4, mm3, mul4, mv3, point, pos, rot_of, rot_to, tr3};
use crate::model::{Bone, EModel};
use crate::{Games, zipr};

pub struct MapRow {
    pub avatar: String,
    pub fh2: String,
    pub fh3: String,
}

fn swap_lr_all(s: &str) -> String {
    s.replace("Left", "\0").replace("Right", "Left").replace('\0', "Right")
}

/// The bone map, both sides.
pub fn bone_map() -> &'static [MapRow] {
    static MAP: std::sync::OnceLock<Vec<MapRow>> = std::sync::OnceLock::new();
    MAP.get_or_init(|| {
        let rows: &[(&str, &str, &str)] = &[
            ("Root", "Hips", "Hips"),
            ("~Waist", "Hips", "Hips"),
            ("BackLower", "Spine", "Spine"),
            ("~BackMiddle", "Spine1", "Spine"),
            ("BackUpper", "Spine2", "Spine1"),
            ("~Chest", "Spine4", "Spine2"),
            ("Neck", "Neck", "Neck"),
            ("~NeckUpper", "Neck1", "Neck1"),
            ("Head", "Head", "Head"),
            ("CollarLeft", "LeftShoulder", "LeftShoulder"),
            ("ShoulderLeft", "LeftArm", "LeftArm"),
            ("~DeltoidLeft", "LeftArmHelper", "LeftArmRollA"),
            ("~UpperArmLeft", "LeftArmRoll", "LeftArmRollB1"),
            ("ElbowLeft", "LeftForearm", "LeftForeArm"),
            ("~ForearmLeft", "LeftForearm", "LeftForeArmRoll2"),
            ("~ForearmTwistLeft", "LeftForarmRoll", "LeftForeArmRoll3"),
            ("WristLeft", "LeftHand", "LeftHand"),
            ("FingerThumbLeft", "LeftHandThumb1", "LeftThumb1"),
            ("FingerThumb2Left", "LeftHandThumb2", "LeftThumb2"),
            ("FingerThumb3Left", "LeftHandThumb3", "LeftThumb3"),
            ("FingerIndexLeft", "LeftHandIndex1", "LeftIndex1"),
            ("FingerIndex2Left", "LeftHandIndex2", "LeftIndex2"),
            ("FingerIndex3Left", "LeftHandIndex3", "LeftIndex3"),
            ("FingerMiddleLeft", "LeftHandMiddle1", "LeftMiddle1"),
            ("FingerMiddle2Left", "LeftHandMiddle2", "LeftMiddle2"),
            ("FingerMiddle3Left", "LeftHandMiddle3", "LeftMiddle3"),
            ("FingerRingLeft", "LeftHandRing1", "LeftRing1"),
            ("FingerRing2Left", "LeftHandRing2", "LeftRing2"),
            ("FingerRing3Left", "LeftHandRing3", "LeftRing3"),
            ("FingerSmallLeft", "LeftHandPinky1", "LeftPinky1"),
            ("FingerSmall2Left", "LeftHandPinky2", "LeftPinky2"),
            ("FingerSmall3Left", "LeftHandPinky3", "LeftPinky3"),
            ("PropLeft", "-", "-"),
            ("SpecialLeft", "-", "-"),
            ("HipLeft", "LeftUpLeg", "LeftUpLeg"),
            ("~ThighLeft", "LeftUpLeg", "LeftUpLegHelper"),
            ("KneeLeft", "LeftLeg", "LeftLeg"),
            ("~CalfLeft", "LeftLeg", "LeftLeg"),
            ("AnkleLeft", "LeftFoot", "LeftFoot"),
            ("ToeLeft", "LeftToeBase", "LeftToeBase"),
        ];
        let mut out = Vec::new();
        for &(a, f2, f3) in rows {
            out.push(MapRow {
                avatar: a.into(),
                fh2: f2.into(),
                fh3: f3.into(),
            });
            if a.contains("Left") {
                out.push(MapRow {
                    avatar: swap_lr_all(a),
                    fh2: swap_lr_all(f2),
                    fh3: swap_lr_all(f3),
                });
            }
        }
        out
    })
}

/// avd's swapLR: Left and Right exchanged, scanning left to right.
fn swap_lr(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        if s[i..].starts_with("Left") {
            out.push_str("Right");
            i += 4;
        } else if s[i..].starts_with("Right") {
            out.push_str("Left");
            i += 5;
        } else {
            out.push(b[i] as char);
            i += 1;
        }
    }
    out
}

fn contains_any(s: &str, subs: &[&str]) -> bool {
    subs.iter().any(|x| s.contains(x))
}

/// The FH2 skin bone (the Stig/default modelbin's 61 bones) of each avatar skin bone.
pub fn fh2_skin_bone(b: &str) -> String {
    let left = !contains_any(b, &["Right"]);
    let l = |s: &str| if left { s.to_string() } else { swap_lr(s) };
    match b {
        "Root" | "~Waist" => return "Hips".into(),
        "BackLower" => return "Spine".into(),
        "~BackMiddle" => return "Spine1".into(),
        "BackUpper" => return "Spine2".into(),
        "~Chest" => return "Spine4".into(),
        "Neck" => return "Neck".into(),
        "~NeckUpper" => return "Neck1".into(),
        "Head" => return "Head".into(),
        _ => {}
    }
    if contains_any(b, &["Collar"]) {
        return l("LeftShoulder");
    }
    if contains_any(b, &["Deltoid", "Shoulder"]) {
        return l("LeftArm");
    }
    if contains_any(b, &["UpperArm"]) {
        return l("LeftArmRoll");
    }
    if contains_any(b, &["ForearmTwist"]) {
        return l("LeftForarmRoll");
    }
    if contains_any(b, &["Forearm", "Elbow"]) {
        return l("LeftForearm");
    }
    if contains_any(b, &["Wrist", "Prop", "Special"]) {
        return l("LeftFingerBase");
    }
    if contains_any(b, &["Thigh", "Hip"]) {
        return l("LeftUpLeg");
    }
    if contains_any(b, &["Calf", "Knee"]) {
        return l("LeftLeg");
    }
    if contains_any(b, &["Ankle"]) {
        return l("LeftFoot");
    }
    if contains_any(b, &["Toe"]) {
        return l("LeftToeBase");
    }
    for r in bone_map() {
        if r.avatar == b {
            return r.fh2.clone();
        }
    }
    "Hips".into()
}

/// The FH2/FH3 bone whose animation drives each avatar joint.
pub fn av_partner(b: &str, fh3: bool) -> String {
    for r in bone_map() {
        if r.avatar == b {
            return if fh3 { r.fh3.clone() } else { r.fh2.clone() };
        }
    }
    String::new()
}

fn skin_target(b: &str, fh3: bool) -> String {
    if !fh3 {
        return fh2_skin_bone(b);
    }
    for r in bone_map() {
        if r.avatar == b && !r.fh3.is_empty() && r.fh3 != "-" {
            return r.fh3.clone();
        }
    }
    String::new()
}

pub const ANIM_JOINTS: [&str; 51] = [
    "Root",
    "BackLower",
    "BackUpper",
    "Neck",
    "Head",
    "CollarLeft",
    "CollarRight",
    "ShoulderLeft",
    "ShoulderRight",
    "ElbowLeft",
    "ElbowRight",
    "WristLeft",
    "WristRight",
    "HipLeft",
    "HipRight",
    "KneeLeft",
    "KneeRight",
    "AnkleLeft",
    "AnkleRight",
    "ToeLeft",
    "ToeRight",
    "FingerThumbLeft",
    "FingerThumb2Left",
    "FingerThumb3Left",
    "FingerIndexLeft",
    "FingerIndex2Left",
    "FingerIndex3Left",
    "FingerMiddleLeft",
    "FingerMiddle2Left",
    "FingerMiddle3Left",
    "FingerRingLeft",
    "FingerRing2Left",
    "FingerRing3Left",
    "FingerSmallLeft",
    "FingerSmall2Left",
    "FingerSmall3Left",
    "FingerThumbRight",
    "FingerThumb2Right",
    "FingerThumb3Right",
    "FingerIndexRight",
    "FingerIndex2Right",
    "FingerIndex3Right",
    "FingerMiddleRight",
    "FingerMiddle2Right",
    "FingerMiddle3Right",
    "FingerRingRight",
    "FingerRing2Right",
    "FingerRing3Right",
    "FingerSmallRight",
    "FingerSmall2Right",
    "FingerSmall3Right",
];

/// The joint each animated joint points at, in the avatar, FH2's rig and FH3's female rig.
fn dir_child() -> &'static HashMap<String, [String; 3]> {
    static M: std::sync::OnceLock<HashMap<String, [String; 3]>> = std::sync::OnceLock::new();
    M.get_or_init(|| {
        let mut m: HashMap<String, [String; 3]> = HashMap::new();
        let mut put = |k: &str, v: [&str; 3]| {
            m.insert(k.to_string(), v.map(|s| s.to_string()));
        };
        put("Root", ["BackUpper", "Spine2", "Spine1"]);
        put("BackLower", ["BackUpper", "Spine2", "Spine1"]);
        put("BackUpper", ["Neck", "Neck", "Neck"]);
        put("Neck", ["Head", "Head", "Head"]);
        for s in ["Left", "Right"] {
            let l = |x: &str| if s == "Left" { x.to_string() } else { swap_lr(x) };
            let mut put2 = |k: String, v: [String; 3]| {
                m.insert(k, v);
            };
            put2(l("CollarLeft"), [l("ShoulderLeft"), l("LeftArm"), l("LeftArm")]);
            put2(l("ShoulderLeft"), [l("ElbowLeft"), l("LeftForearm"), l("LeftForeArm")]);
            put2(l("ElbowLeft"), [l("WristLeft"), l("LeftHand"), l("LeftHand")]);
            put2(l("WristLeft"), [l("FingerMiddleLeft"), l("LeftHandMiddle1"), l("LeftMiddle1")]);
            put2(l("HipLeft"), [l("KneeLeft"), l("LeftLeg"), l("LeftLeg")]);
            put2(l("KneeLeft"), [l("AnkleLeft"), l("LeftFoot"), l("LeftFoot")]);
            put2(l("AnkleLeft"), [l("ToeLeft"), l("LeftToeBase"), l("LeftToeBase")]);
            for f in [
                ["Thumb", "Thumb", "Thumb"],
                ["Index", "Index", "Index"],
                ["Middle", "Middle", "Middle"],
                ["Ring", "Ring", "Ring"],
                ["Small", "Pinky", "Pinky"],
            ] {
                let (a1, a2, a3) = (
                    format!("Finger{}Left", f[0]),
                    format!("Finger{}2Left", f[0]),
                    format!("Finger{}3Left", f[0]),
                );
                let (h2, h3) = (format!("LeftHand{}2", f[1]), format!("LeftHand{}3", f[1]));
                let (t2, t3) = (format!("Left{}2", f[2]), format!("Left{}3", f[2]));
                put2(l(&a1), [l(&a2), l(&h2), l(&t2)]);
                put2(l(&a2), [l(&a3), l(&h3), l(&t3)]);
            }
        }
        m
    })
}

fn arm_chain(name: &str) -> bool {
    ["~UpperArm", "~Deltoid", "Elbow", "~Forearm", "~ForearmTwist", "Wrist"]
        .iter()
        .any(|b| name == format!("{b}Left") || name == format!("{b}Right"))
}

fn descends(av: &Avatar, i: usize, anc: usize) -> bool {
    let mut p = av.bones[i].parent;
    while p >= 0 {
        if p as usize == anc {
            return true;
        }
        p = av.bones[p as usize].parent;
    }
    false
}

/// Where a rig comes from and the bone renamed to mark it as ours (same length; a mesh-node bone of the skeleton).
#[derive(Clone, Debug)]
pub struct RigSrc {
    pub kind: String,
    pub zip: PathBuf,
    pub mark_from: String,
    pub mark_to: String,
    pub fh3: bool,
    pub target: [String; 2],
    pub poles: [[String; 2]; 2],
}

impl RigSrc {
    /// "f": FH3's female rig (FH3 only); "s": the Stig's.
    pub fn of(kind: &str, g: &Games) -> Result<RigSrc, String> {
        let t = |a: &str, b: &str| [a.to_string(), b.to_string()];
        match kind {
            "f" => Ok(RigSrc {
                kind: "f".into(),
                zip: g.fh3_drivers().ok_or("FH3 is not installed")?.join("female.zip"),
                mark_from: "BASE_Head_LOD0".into(),
                mark_to: "AVDR_Head_LOD0".into(),
                fh3: true,
                target: t("LeftHand", "RightHand"),
                poles: [t("LeftArm", "LeftForeArm"), t("RightArm", "RightForeArm")],
            }),
            "s" => Ok(RigSrc {
                kind: "s".into(),
                zip: g.fh2_drivers().join("stig.zip"),
                mark_from: "Helmet_LOD0".into(),
                mark_to: "AVDR_S_LOD0".into(),
                fh3: false,
                target: t("LeftHand", "RightHand"),
                poles: [t("LeftArm", "LeftForearm"), t("RightArm", "RightForearm")],
            }),
            k => Err(format!("no rig {k:?}")),
        }
    }
}

#[derive(Clone, Debug)]
pub struct MeshBone {
    pub skel: usize,
    pub name: String,
    pub gran: usize,
    pub anchor: usize,
    pub swing: usize,
    pub bind: M4,
}

pub struct RigBuild<'a> {
    pub src: RigSrc,
    pub av: &'a Avatar,
    pub gr: Skel,
    pub rest: Vec<M4>,
    pub mskel: Vec<Bone>,
    pub partner: Vec<i64>,
    pub m: Vec<M3>,
    pub seg: Vec<usize>,
    pub c: Vec<M3>,
    pub stretch: Vec<bool>,
    pub skin_to: Vec<i64>,
    pub mesh: Vec<MeshBone>,
    pub root: i64,
    pub hips: usize,
    pub arm: [[usize; 3]; 2],
    pub target: [usize; 2],
    pub pole: [[i64; 2]; 2],
}

pub struct FrameOut {
    pub world: Vec<M4>,
    pub d: Vec<M3>,
    pub p: Vec<V3>,
    pub reach: [f64; 2],
    pub arm_len: [f64; 2],
}

impl<'a> RigBuild<'a> {
    pub fn new(av: &'a Avatar, src: RigSrc) -> Result<RigBuild<'a>, String> {
        let mut z = zipr::Zip::open(&src.zip)?;
        let g = Gr2::open(&z.read("driver.gr2")?)?;
        let gr = skeleton_of(&g.root())?;
        let em = EModel::load(&z.read("driver.modelbin")?)?;
        let rest = gr.world(None, 0.0);
        let n = av.bones.len();
        for (i, b) in av.bones.iter().enumerate() {
            if b.parent >= i as i64 {
                return Err(format!("avatar bone {} comes before its parent", b.name));
            }
        }
        let mut rb = RigBuild {
            src,
            av,
            gr,
            rest,
            mskel: em.bones,
            partner: vec![-1; n],
            m: vec![IDENT3; n],
            seg: vec![0; n],
            c: vec![IDENT3; n],
            stretch: vec![false; n],
            skin_to: vec![-1; n],
            mesh: Vec::new(),
            root: -1,
            hips: 0,
            arm: [[0; 3]; 2],
            target: [0; 2],
            pole: [[-1; 2]; 2],
        };
        let fh3 = rb.src.fh3;
        let col = if fh3 { 2 } else { 1 };
        let mut driven = vec![false; n];
        for j in ANIM_JOINTS {
            let i = av.index(j);
            let k = rb.gr.index(&av_partner(j, fh3));
            if i < 0 || k < 0 {
                continue;
            }
            let mut c = IDENT3;
            let mut pj = j.to_string();
            for _ in 0..3 {
                if pj.is_empty() {
                    break;
                }
                if let Some(d) = dir_child().get(&pj) {
                    let (ra, rbn) = (rb.gr.index(&av_partner(&pj, fh3)), rb.gr.index(&d[col]));
                    if ra >= 0 && rbn >= 0 {
                        let dr = (pos(&rb.rest[rbn as usize]) - pos(&rb.rest[ra as usize])).norm();
                        let da = (av.joint(&d[0]) - av.joint(&pj)).norm();
                        c = rot_to(dr, da);
                    }
                    break;
                }
                let par = av.bones[av.index(&pj) as usize].parent;
                if par < 0 {
                    break;
                }
                pj = av.bones[par as usize].name.clone();
            }
            let i = i as usize;
            rb.partner[i] = k;
            rb.c[i] = c;
            rb.m[i] = mm3(&tr3(&rot_of(&rb.rest[k as usize])), &tr3(&c));
            driven[i] = true;
        }
        for (i, b) in av.bones.iter().enumerate() {
            rb.seg[i] = if driven[i] || b.parent < 0 { i } else { rb.seg[b.parent as usize] };
            rb.stretch[i] = arm_chain(&b.name);
        }
        rb.root = av.index("Root");
        let hips = rb.gr.index("Hips");
        for (s, nm) in ["Left", "Right"].iter().enumerate() {
            let a = [
                av.index(&format!("Shoulder{nm}")),
                av.index(&format!("Elbow{nm}")),
                av.index(&format!("Wrist{nm}")),
            ];
            if a.iter().any(|&x| x < 0) {
                return Err(format!("avatar: no {nm} arm"));
            }
            rb.arm[s] = a.map(|x| x as usize);
            let t = rb.gr.index(&rb.src.target[s]);
            if t < 0 {
                return Err(format!("rig {}: no wrist bones", rb.src.kind));
            }
            rb.target[s] = t as usize;
            rb.pole[s] = [rb.gr.index(&rb.src.poles[s][0]), rb.gr.index(&rb.src.poles[s][1])];
        }
        if hips < 0 {
            return Err(format!("rig {}: no Hips", rb.src.kind));
        }
        rb.hips = hips as usize;
        // mesh bones: the rig skin bone of every avatar bone that carries weight (walking up for bones the map
        // leaves out), anchored at the avatar bone nearest the root among those mapped to it
        let mut weighted = vec![false; n];
        for p in &av.parts {
            for v in 0..p.w.len() {
                for c in 0..4 {
                    if p.w[v][c] > 0.0 {
                        weighted[p.j[v][c]] = true;
                    }
                }
            }
        }
        let mut by_skel: HashMap<usize, usize> = HashMap::new();
        for i in 0..n {
            rb.skin_to[i] = -1;
            if !weighted[i] {
                continue;
            }
            let mut a = i as i64;
            let mut k: i64 = -1;
            while a >= 0 {
                let t = skin_target(&av.bones[a as usize].name, fh3);
                if !t.is_empty() {
                    k = rb.mskel.iter().position(|b| b.name == t).map(|x| x as i64).unwrap_or(-1);
                    if k >= 0 && rb.gr.index(&t) >= 0 {
                        break;
                    }
                }
                a = av.bones[a as usize].parent;
            }
            if k < 0 {
                return Err(format!("rig {}: no skin bone for avatar bone {}", rb.src.kind, av.bones[i].name));
            }
            let k = k as usize;
            let mi = match by_skel.get(&k) {
                Some(&mi) => {
                    if i < rb.mesh[mi].anchor {
                        rb.mesh[mi].anchor = i;
                    }
                    mi
                }
                None => {
                    let mi = rb.mesh.len();
                    by_skel.insert(k, mi);
                    let name = rb.mskel[k].name.clone();
                    let gran = rb.gr.index(&name);
                    if gran < 0 {
                        return Err(format!("rig {}: mesh bone {name} not in driver.gr2", rb.src.kind));
                    }
                    rb.mesh.push(MeshBone {
                        skel: k,
                        name,
                        gran: gran as usize,
                        anchor: i,
                        swing: 0,
                        bind: [0.0; 16],
                    });
                    mi
                }
            };
            rb.skin_to[i] = mi as i64;
        }
        for mi in 0..rb.mesh.len() {
            let a = rb.mesh[mi].anchor;
            let seg = rb.seg[a];
            let mut swing = 0;
            for s in 0..2 {
                if seg == rb.arm[s][0] {
                    swing = 1 + 2 * s;
                } else if seg == rb.arm[s][1] {
                    swing = 2 + 2 * s;
                }
            }
            let r = mm3(&rb.c[seg], &rot_of(&rb.rest[rb.mesh[mi].gran]));
            rb.mesh[mi].swing = swing;
            rb.mesh[mi].bind = col_to_row(&r, av.bones[a].pos);
        }
        Ok(rb)
    }

    /// What the DLL does to one sampled pose: `w` the rig's world matrices as Granny built them (row vectors).
    pub fn frame(&self, w: &[M4], seat: V3, arm_k: f64) -> FrameOut {
        let av = self.av;
        let n = av.bones.len();
        let mut d = vec![IDENT3; n];
        let mut p = vec![V3::ZERO; n];
        let off = |i: usize| {
            let o = av.bones[i].pos - av.bones[av.bones[i].parent as usize].pos;
            if self.stretch[i] { o * arm_k } else { o }
        };
        for i in 0..n {
            let b = &av.bones[i];
            d[i] = if self.partner[i] >= 0 {
                mm3(&rot_of(&w[self.partner[i] as usize]), &self.m[i])
            } else if b.parent >= 0 {
                d[b.parent as usize]
            } else {
                IDENT3
            };
            p[i] = if b.parent < 0 {
                pos(&w[self.hips]) + seat
            } else {
                p[b.parent as usize] + mv3(&d[b.parent as usize], off(i))
            };
        }
        let mut out = FrameOut {
            world: Vec::new(),
            d: Vec::new(),
            p: Vec::new(),
            reach: [0.0; 2],
            arm_len: [0.0; 2],
        };
        let mut swing = [IDENT3; 5];
        for s in 0..2 {
            let (sh, el, wr) = (self.arm[s][0], self.arm[s][1], self.arm[s][2]);
            let t = pos(&w[self.target[s]]);
            let ss = p[sh];
            let (l1, l2) = ((p[el] - ss).len(), (p[wr] - p[el]).len());
            let dd = t - ss;
            let dl = dd.len();
            out.reach[s] = dl;
            out.arm_len[s] = l1 + l2;
            if dl < 1e-6 || l1 < 1e-6 || l2 < 1e-6 {
                continue;
            }
            let reach = gmax((l1 - l2).abs() + 1e-5, gmin(dl, (l1 + l2) * 0.9999));
            let dir = dd * (1.0 / dl);
            let mut pole = V3::ZERO;
            if self.pole[s][0] >= 0 && self.pole[s][1] >= 0 {
                let sp = pos(&w[self.pole[s][0] as usize]);
                let ds = (t - sp).norm();
                pole = pos(&w[self.pole[s][1] as usize]) - sp;
                pole = pole - ds * pole.dot(ds);
                pole = pole - dir * pole.dot(dir);
            }
            if pole.len() < 1e-6 {
                pole = p[el] - ss;
                pole = pole - dir * pole.dot(dir);
            }
            if pole.len() < 1e-9 {
                continue;
            }
            let pole = pole.norm();
            let cos_a = gmax(-1.0, gmin(1.0, (l1 * l1 + reach * reach - l2 * l2) / (2.0 * l1 * reach)));
            let sin_a = (1.0 - cos_a * cos_a).sqrt();
            let e = ss + dir * (l1 * cos_a) + pole * (l1 * sin_a);
            let wp = ss + dir * reach;
            let su = rot_to((p[el] - ss).norm(), (e - ss).norm());
            let sf = rot_to((p[wr] - p[el]).norm(), (wp - e).norm());
            swing[1 + 2 * s] = su;
            swing[2 + 2 * s] = sf;
            d[sh] = mm3(&su, &d[sh]);
            d[el] = mm3(&sf, &d[el]);
            for i in sh + 1..n {
                if !descends(av, i, sh) {
                    continue;
                }
                let par = av.bones[i].parent as usize;
                if self.partner[i] < 0 {
                    d[i] = d[par];
                }
                p[i] = p[par] + mv3(&d[par], off(i));
            }
        }
        out.world = w.to_vec();
        for m in &self.mesh {
            let r = mm3(&swing[m.swing], &rot_of(&w[m.gran]));
            out.world[m.gran] = col_to_row(&r, p[m.anchor]);
        }
        out.d = d;
        out.p = p;
        out
    }

    /// The avatar's mesh under the mesh bones (composite = inverse bind x world, as Granny builds it).
    pub fn skin(&self, world: &[M4]) -> Vec<Vec<V3>> {
        let comp: Vec<M4> = self.mesh.iter().map(|m| mul4(&inv4(&m.bind), &world[m.gran])).collect();
        self.av
            .parts
            .iter()
            .map(|p| {
                p.p.iter()
                    .enumerate()
                    .map(|(v, &x)| {
                        let mut acc = V3::ZERO;
                        let mut tw = 0.0;
                        for c in 0..4 {
                            let wt = p.w[v][c];
                            if wt <= 0.0 {
                                continue;
                            }
                            acc = acc + point(&comp[self.skin_to[p.j[v][c]] as usize], x) * wt;
                            tw += wt;
                        }
                        if tw > 0.0 { acc * (1.0 / tw) } else { x }
                    })
                    .collect()
            })
            .collect()
    }

    /// `skin`'s vertices of the parts `keep` picks, appended to `out` in part order.
    pub fn skin_parts(&self, world: &[M4], keep: impl Fn(usize) -> bool, out: &mut Vec<V3>) {
        let comp: Vec<M4> = self.mesh.iter().map(|m| mul4(&inv4(&m.bind), &world[m.gran])).collect();
        for (k, p) in self.av.parts.iter().enumerate() {
            if !keep(k) {
                continue;
            }
            for (v, &x) in p.p.iter().enumerate() {
                let mut acc = V3::ZERO;
                let mut tw = 0.0;
                for c in 0..4 {
                    let wt = p.w[v][c];
                    if wt <= 0.0 {
                        continue;
                    }
                    acc = acc + point(&comp[self.skin_to[p.j[v][c]] as usize], x) * wt;
                    tw += wt;
                }
                out.push(if tw > 0.0 { acc * (1.0 / tw) } else { x });
            }
        }
    }

    /// avatar-driver/tests/frame_test.c's frames file for these poses: the rig's bone names, then per pose the seat, the arm
    /// stretch, the world matrices in (f32, row vectors) and the world matrices RigBuild::frame makes of them.
    pub fn frame_test_vectors(&self, frames: &[(Vec<M4>, V3, f64)]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&(self.gr.names.len() as u32).to_le_bytes());
        for n in &self.gr.names {
            out.extend_from_slice(&(n.len() as u32).to_le_bytes());
            out.extend_from_slice(n.as_bytes());
        }
        out.extend_from_slice(&(frames.len() as u32).to_le_bytes());
        let f32s = |out: &mut Vec<u8>, w: &[M4]| {
            for v in w.iter().flatten() {
                out.extend_from_slice(&(*v as f32).to_le_bytes());
            }
        };
        for (w, seat, arm_k) in frames {
            for c in 0..3 {
                out.extend_from_slice(&seat[c].to_le_bytes());
            }
            out.extend_from_slice(&arm_k.to_le_bytes());
            f32s(&mut out, w);
            f32s(&mut out, &self.frame(w, *seat, *arm_k).world);
        }
        out
    }

    /// The rig block AvatarDriver.dll reads (avatar-driver/src/avrig.c, av_read_rigs).
    pub fn write_rig(&self, w: &mut String) {
        let gn = |i: usize| self.gr.names[i].clone();
        let _ = writeln!(
            w,
            "rig {} {} {} {} {}",
            self.src.kind,
            self.src.mark_to,
            gn(self.hips),
            gn(self.target[0]),
            gn(self.target[1])
        );
        let _ = writeln!(
            w,
            "arm {} {} {} {} {} {}",
            self.arm[0][0], self.arm[0][1], self.arm[0][2], self.arm[1][0], self.arm[1][1], self.arm[1][2]
        );
        if self.pole.iter().flatten().all(|&x| x >= 0) {
            let _ = writeln!(
                w,
                "pole {} {} {} {}",
                gn(self.pole[0][0] as usize),
                gn(self.pole[0][1] as usize),
                gn(self.pole[1][0] as usize),
                gn(self.pole[1][1] as usize)
            );
        }
        for (i, b) in self.av.bones.iter().enumerate() {
            let _ = write!(
                w,
                "b {} {:.7} {:.7} {:.7} {}",
                b.parent,
                b.pos[0],
                b.pos[1],
                b.pos[2],
                if self.stretch[i] { 1 } else { 0 }
            );
            if self.partner[i] >= 0 {
                let _ = write!(w, " {}", gn(self.partner[i] as usize));
                for v in &self.m[i] {
                    let _ = write!(w, " {v:.9}");
                }
            } else {
                w.push_str(" -");
            }
            let _ = writeln!(w, "  # {}", b.name);
        }
        for m in &self.mesh {
            let _ = writeln!(w, "m {} {} {}", m.name, m.anchor, m.swing);
        }
        w.push_str("end\n");
    }
}
