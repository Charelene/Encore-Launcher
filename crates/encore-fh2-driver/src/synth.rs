//! A made-up avatar on a made-up rig, and poses for it, for AvatarDriver.dll's pose code in CI (avatar-driver/tests/frame_test.c):
//! the rig file and the frames `fh2driver ctest` writes from the game's own rigs and animations, here from no game file at all. Every
//! number is invented: the bones are named as FH2's Granny rigs name theirs (Hips, LeftArm, LeftForeArm, LeftHand ...) and the avatar's
//! as XAM's skeleton does (ShoulderLeft, ElbowLeft, WristLeft ...), the rotations and positions come from a fixed pseudo-random sequence.
//! What it holds avrig.c to is RigBuild::frame, the code the real vectors check it against too.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::anim::Skel;
use crate::avatar::{Avatar, JsonAvatar, JsonBone};
use crate::math::{IDENT3, IDENT4, M3, M4, V3, axis_angle, col_to_row};
use crate::rig::{MeshBone, RigBuild, RigSrc};

/// A fixed sequence (xorshift64*), the same on every machine.
struct Seq(u64);

impl Seq {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11) as f64 / (1u64 << 53) as f64
    }
    /// -s..s
    fn sym(&mut self, s: f64) -> f64 {
        (self.next() * 2.0 - 1.0) * s
    }
    fn rot(&mut self, max: f64) -> M3 {
        let k = V3::new(self.sym(1.0), self.sym(1.0), self.sym(1.0) + 1e-3).norm();
        axis_angle(k, self.sym(max))
    }
}

const AVATAR: [(&str, i64, [f64; 3]); 12] = [
    ("Root", -1, [0.0, 0.0, 0.0]),
    ("Pelvis", 0, [0.0, 0.95, 0.0]),
    ("Spine", 1, [0.0, 1.15, 0.01]),
    ("Neck", 2, [0.0, 1.45, 0.0]),
    ("Head", 3, [0.0, 1.6, 0.02]),
    ("ShoulderLeft", 2, [0.17, 1.4, 0.0]),
    ("ElbowLeft", 5, [0.43, 1.38, -0.01]),
    ("WristLeft", 6, [0.66, 1.37, 0.0]),
    ("ShoulderRight", 2, [-0.17, 1.4, 0.0]),
    ("ElbowRight", 8, [-0.43, 1.38, -0.01]),
    ("WristRight", 9, [-0.66, 1.37, 0.0]),
    ("FingerLeft", 7, [0.74, 1.36, 0.01]),
];

const RIG: [(&str, i64); 15] = [
    ("Root", -1),
    ("Hips", 0),
    ("Spine", 1),
    ("Head", 2),
    ("LeftArm", 2),
    ("LeftForeArm", 4),
    ("LeftHand", 5),
    ("RightArm", 2),
    ("RightForeArm", 7),
    ("RightHand", 8),
    ("AVDR_X_LOD0", 3),
    ("Body_LOD0", 1),
    ("ArmL_LOD0", 4),
    ("ForeArmL_LOD0", 5),
    ("ForeArmR_LOD0", 8),
];

/// The made-up avatar.
pub fn avatar() -> Avatar {
    let j = JsonAvatar {
        female: true,
        bones: AVATAR
            .iter()
            .map(|&(name, parent, pos)| JsonBone {
                name: name.into(),
                parent,
                pos,
            })
            .collect(),
        parts: Vec::new(),
    };
    Avatar::from_export(&j, &HashMap::new()).expect("the made-up avatar")
}

/// The made-up rig for `av` (from [`avatar`]): avatar bones driven by rig bones through invented rotations, the arms stretched,
/// poles on both arms, and mesh bones of every swing (none, upper and fore arm on each side).
pub fn rig(av: &Avatar) -> RigBuild<'_> {
    let names: Vec<&str> = RIG.iter().map(|r| r.0).collect();
    let parents: Vec<i64> = RIG.iter().map(|r| r.1).collect();
    let gr = Skel::named(&names, &parents);
    let g = |n: &str| gr.index(n);
    let n = av.bones.len();
    let mut s = Seq(0x5eed_a7a7_d21e_0001);
    let drive = [
        ("Pelvis", "Hips"),
        ("Spine", "Spine"),
        ("Head", "Head"),
        ("ShoulderLeft", "LeftArm"),
        ("ElbowLeft", "LeftForeArm"),
        ("WristLeft", "LeftHand"),
        ("ShoulderRight", "RightArm"),
        ("ElbowRight", "RightForeArm"),
        ("WristRight", "RightHand"),
    ];
    let mut partner = vec![-1; n];
    let mut m = vec![IDENT3; n];
    for (a, r) in drive {
        let i = av.index(a) as usize;
        partner[i] = g(r);
        m[i] = s.rot(0.6);
    }
    let stretch: Vec<bool> = av
        .bones
        .iter()
        .map(|b| b.name.starts_with("Elbow") || b.name.starts_with("Wrist"))
        .collect();
    let mesh = [
        ("Body_LOD0", "Pelvis", 0),
        ("ArmL_LOD0", "ShoulderLeft", 1),
        ("ForeArmL_LOD0", "ElbowLeft", 2),
        ("ForeArmR_LOD0", "ElbowRight", 4),
    ]
    .iter()
    .map(|&(name, anchor, swing)| MeshBone {
        skel: 0,
        name: name.into(),
        gran: g(name) as usize,
        anchor: av.index(anchor) as usize,
        swing,
        bind: IDENT4,
    })
    .collect();
    let idx = |a: &str| av.index(a) as usize;
    RigBuild {
        src: RigSrc {
            kind: "x".into(),
            zip: PathBuf::new(),
            mark_from: String::new(),
            mark_to: "AVDR_X_LOD0".into(),
            fh3: true,
            target: ["LeftHand".into(), "RightHand".into()],
            poles: [["LeftArm".into(), "LeftForeArm".into()], ["RightArm".into(), "RightForeArm".into()]],
        },
        av,
        rest: vec![IDENT4; gr.names.len()],
        mskel: Vec::new(),
        partner,
        m,
        seg: (0..n).collect(),
        c: vec![IDENT3; n],
        stretch,
        skin_to: vec![-1; n],
        mesh,
        root: av.index("Root"),
        hips: g("Hips") as usize,
        arm: [
            [idx("ShoulderLeft"), idx("ElbowLeft"), idx("WristLeft")],
            [idx("ShoulderRight"), idx("ElbowRight"), idx("WristRight")],
        ],
        target: [g("LeftHand") as usize, g("RightHand") as usize],
        pole: [[g("LeftArm"), g("LeftForeArm")], [g("RightArm"), g("RightForeArm")]],
        gr,
    }
}

/// `count` poses: every rig bone turned and moved at random (the hands near and past the arm's reach),
/// the seat moved and the arms stretched by a little, as the car list does.
pub fn frames(rb: &RigBuild, count: usize) -> Vec<(Vec<M4>, V3, f64)> {
    let mut s = Seq(0xf4a3_e500_0000_0002);
    (0..count)
        .map(|_| {
            let w: Vec<M4> = (0..rb.gr.names.len())
                .map(|_| col_to_row(&s.rot(3.0), V3::new(s.sym(0.8), 0.6 + s.sym(0.9), s.sym(0.8))))
                .collect();
            (w, V3::new(s.sym(0.03), s.sym(0.03), s.sym(0.03)), 1.0 + s.sym(0.1))
        })
        .collect()
}
