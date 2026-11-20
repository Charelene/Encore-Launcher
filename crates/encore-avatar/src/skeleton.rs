//! The avatar skeleton XAM carries (one per skeleton version: pointers at 0x81A975E8, sizes at 0x81633FB4,
//! 538 bytes each in 2.0.17559), read by 0x81970830 -> 0x81970070 (count), 0x81970368 (header), 0x819704d0
//! (bones). Bit-packed, least significant bit first:
//!   0x000 32 bone count (at most 72)
//!   0x020    quantizer A (0x92 bits: scale f32, offset xyz f32, widths xyz 6 bits; the HCP lattice of meshes)
//!   0x0B2    quantizer B (0x92 bits)
//!   0x144    per bone: parent index 8 bits (0xFF root), a vec3 in A, a vec3 in B
//! A is the bind translation (relative to the parent) and B the bind rotation as three components
//! (reading: quaternion x y z with w >= 0 implied; XAM converts it in VMX128 code Ghidra cannot decode).

use crate::anim::Quant;
use crate::mesh::Bits;

/// Bone names: the XNA Framework 4.0 `AvatarBone` enumeration (Microsoft's XNA Game Studio 4.0 documentation,
/// "AvatarBone Enumeration") for the 55 bones it lists. It leaves 16 out ("used only when building an animation in
/// an animation package"); those carry a `~` and a name of ours from where they sit in the bind skeleton and which
/// bones they hang from (reading).
pub const NAMES: [&str; 71] = [
    "Root",
    "BackLower",
    "HipLeft",
    "HipRight",
    "~Waist",
    "BackUpper",
    "KneeLeft",
    "~ThighLeft",
    "KneeRight",
    "~ThighRight",
    "~BackMiddle",
    "AnkleLeft",
    "CollarLeft",
    "~CalfLeft",
    "Neck",
    "AnkleRight",
    "CollarRight",
    "~CalfRight",
    "~Chest",
    "Head",
    "ShoulderLeft",
    "ToeLeft",
    "ShoulderRight",
    "ToeRight",
    "~NeckUpper",
    "ElbowLeft",
    "~UpperArmLeft",
    "~DeltoidLeft",
    "ElbowRight",
    "~UpperArmRight",
    "~DeltoidRight",
    "~ForearmTwistLeft",
    "~ForearmLeft",
    "WristLeft",
    "~ForearmTwistRight",
    "~ForearmRight",
    "WristRight",
    "FingerIndexLeft",
    "FingerMiddleLeft",
    "FingerRingLeft",
    "FingerSmallLeft",
    "PropLeft",
    "SpecialLeft",
    "FingerThumbLeft",
    "FingerIndexRight",
    "FingerMiddleRight",
    "FingerRingRight",
    "FingerSmallRight",
    "PropRight",
    "SpecialRight",
    "FingerThumbRight",
    "FingerIndex2Left",
    "FingerMiddle2Left",
    "FingerRing2Left",
    "FingerSmall2Left",
    "FingerThumb2Left",
    "FingerIndex2Right",
    "FingerMiddle2Right",
    "FingerRing2Right",
    "FingerSmall2Right",
    "FingerThumb2Right",
    "FingerIndex3Left",
    "FingerMiddle3Left",
    "FingerRing3Left",
    "FingerSmall3Left",
    "FingerThumb3Left",
    "FingerIndex3Right",
    "FingerMiddle3Right",
    "FingerRing3Right",
    "FingerSmall3Right",
    "FingerThumb3Right",
];

#[derive(Debug, Clone)]
pub struct Bone {
    pub parent: Option<usize>,
    pub t: [f32; 3],
    pub r: [f32; 3],
}

fn quant(b: &Bits, at: usize) -> Quant {
    let f = |o: usize| f32::from_bits(b.get(at + o, 32) as u32);
    Quant {
        scale: f(0),
        off: [f(0x20), f(0x40), f(0x60)],
        w: [b.get(at + 0x80, 6) as usize, b.get(at + 0x86, 6) as usize, b.get(at + 0x8c, 6) as usize],
    }
}

pub fn parse(d: &[u8]) -> Result<Vec<Bone>, String> {
    let b = Bits::new(d);
    let n = b.get(0, 32) as usize;
    if n == 0 || n > 72 {
        return Err(format!("bone count {n}"));
    }
    let qa = quant(&b, 0x20);
    let qb = quant(&b, 0xb2);
    let per = 8 + qa.bits() + qb.bits();
    if 0x144 + n * per > d.len() * 8 {
        return Err("bones run past the data".into());
    }
    let mut out = Vec::with_capacity(n);
    let mut p = 0x144;
    for _ in 0..n {
        let parent = b.get(p, 8) as usize;
        let t = qa.decode(&b, p + 8);
        let r = qb.decode(&b, p + 8 + qa.bits());
        out.push(Bone {
            parent: if parent >= n { None } else { Some(parent) },
            t,
            r,
        });
        p += per;
    }
    Ok(out)
}

pub type Quat = [f32; 4];

/// Quaternion from three stored components (x, y, z), w = sqrt(1 - |xyz|^2). Only the bind skeleton's rotations
/// (quantizer B) still go through this reading; animation channels use `exp`.
pub fn quat(r: [f32; 3]) -> Quat {
    let s = r[0] * r[0] + r[1] * r[1] + r[2] * r[2];
    [r[0], r[1], r[2], (1.0 - s).max(0.0).sqrt()]
}

/// An animation rotation channel as the avatar library rebuilds it (0x9214fdb0, called per channel by
/// 0x92150100): the stored vector is the quaternion's logarithm, axis x half-angle, so q = (v/|v| sin|v|, cos|v|).
/// |v| comes from vmsum3fp + vrsqrtefp with one Newton step, sin and cos from XNA Math's XMVectorSinCos series
/// (coefficients 0x92000aa0 / 0x92000ad0, range reduced by 2 pi at 0x92000b50), 1/|v| from vrefp with one
/// Newton step; where |v| is within 2^-23 of zero (vcmpbfp against 13 << 26) the vector is kept as it is.
pub fn exp(v: [f32; 3]) -> Quat {
    let a = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let (s, c) = a.sin_cos();
    if a <= f32::from_bits(13 << 26) {
        return [v[0], v[1], v[2], c];
    }
    let k = s / a;
    [v[0] * k, v[1] * k, v[2] * k, c]
}

pub fn qmul(a: Quat, b: Quat) -> Quat {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

pub fn qrot(q: Quat, v: [f32; 3]) -> [f32; 3] {
    let p = qmul(qmul(q, [v[0], v[1], v[2], 0.0]), [-q[0], -q[1], -q[2], q[3]]);
    [p[0], p[1], p[2]]
}

/// World rotation and position of every bone from local (parent-relative) rotations and translations.
pub fn world(bones: &[Bone], local_r: &[Quat], local_t: &[[f32; 3]]) -> Vec<(Quat, [f32; 3])> {
    let mut w: Vec<(Quat, [f32; 3])> = vec![([0.0, 0.0, 0.0, 1.0], [0.0; 3]); bones.len()];
    for i in 0..bones.len() {
        w[i] = match bones[i].parent {
            Some(p) if p < i => {
                let (pr, pt) = w[p];
                let t = qrot(pr, local_t[i]);
                (qmul(pr, local_r[i]), [pt[0] + t[0], pt[1] + t[1], pt[2] + t[2]])
            }
            _ => (local_r[i], local_t[i]),
        };
    }
    w
}

/// The bind skeleton's absolute joint positions (the stored translations are model space; bind rotations
/// are identity in this skeleton).
pub fn bind_positions(bones: &[Bone]) -> Vec<[f32; 3]> {
    bones.iter().map(|b| b.t).collect()
}

/// Per-bone scale from the manifest's body size, as the avatar library builds it (0x92151358):
/// height (+0x08) and width (+0x04) are -1..1; each side has a per-bone target table and the bone's scale is
/// multiplied by 1 + |value| * (target - 1) (0x92150610). Tables from AvatarEditor.xex 0x92017F30..0x9201E2E0;
/// the heavier tables are first damped to 1 + 0.6 * (t - 1) (constant 0x92085D18); the thinner ones are the
/// skeleton-version-2 set. Height also scales bone 0's position (the hips move with the legs).
pub fn body_size(width: f32, height: f32, female: bool) -> (Vec<[f32; 3]>, f32) {
    let mut s = vec![[1f32; 3]; 72];
    let blend = |s: &mut Vec<[f32; 3]>, table: &[(usize, [f32; 3])], amount: f32, damp: f32| {
        let a = amount.clamp(0.0, 1.0);
        for &(b, t) in table {
            for k in 0..3 {
                let t = 1.0 + damp * (t[k] - 1.0);
                s[b][k] *= 1.0 + a * (t - 1.0);
            }
        }
    };
    // Height: bone 0 (everything below the hips' transform) and the head, counter-scaled.
    let (root, head) = if height >= 0.0 { (1.1, 0.9) } else { (0.9, 1.05) };
    blend(&mut s, &[(0, [root; 3]), (19, [head; 3])], height.abs(), 1.0);
    let root_pos = 1.0 + height.abs().clamp(0.0, 1.0) * (root - 1.0);
    // Width: arm bones, leg bones, neck, chest, spine, lower spine.
    let arms = [26usize, 27, 29, 30, 32, 35];
    let legs = [7usize, 9, 13, 17];
    let (a, l, neck, chest, spine, low, damp) = match (width >= 0.0, female) {
        (true, false) => (
            [1.0, 1.5, 1.5],
            [1.5, 1.0, 1.5],
            [1.9, 1.0, 1.5],
            [1.5, 1.0, 1.4],
            [1.8, 1.0, 1.9],
            [1.6, 1.6, 2.2],
            0.6,
        ),
        (true, true) => (
            [1.0, 1.6, 1.6],
            [1.6, 1.0, 1.6],
            [2.0, 1.0, 1.6],
            [1.6, 1.0, 1.6],
            [1.6, 1.0, 2.0],
            [1.5, 1.5, 2.0],
            0.6,
        ),
        (false, false) => (
            [1.0, 0.76, 0.76],
            [0.76, 1.0, 0.76],
            [0.76, 1.0, 0.76],
            [0.92, 1.0, 0.84],
            [0.68, 1.0, 0.68],
            [0.84, 1.0, 0.92],
            1.0,
        ),
        (false, true) => (
            [1.0, 0.82, 0.82],
            [0.82, 1.0, 0.82],
            [0.82, 1.0, 0.82],
            [0.88, 1.0, 0.82],
            [0.82, 1.0, 0.7],
            [0.79, 1.0, 0.82],
            1.0,
        ),
    };
    let mut table: Vec<(usize, [f32; 3])> = arms.iter().map(|&b| (b, a)).collect();
    table.extend(legs.iter().map(|&b| (b, l)));
    table.extend([(24, neck), (18, chest), (10, spine), (4, low)]);
    blend(&mut s, &table, width.abs(), damp);
    (s, root_pos)
}

type M3 = [[f32; 3]; 3];

fn m_of_q(q: Quat) -> M3 {
    let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ]
}

fn mm(a: &M3, b: &M3) -> M3 {
    let mut r = [[0f32; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            r[i][j] = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    r
}

fn mv(a: &M3, v: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i][0] * v[0] + a[i][1] * v[1] + a[i][2] * v[2])
}

/// Like `pose`, with a local scale per bone that carries down to the children (local = T * R * S).
/// Returns world (linear part, position) per bone.
pub fn pose_scaled(bones: &[Bone], rot: &[Quat], dt: &[[f32; 3]], scale: &[[f32; 3]], root_pos: f32) -> Vec<(M3, [f32; 3])> {
    let p = bind_positions(bones);
    let id: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let mut w: Vec<(M3, [f32; 3])> = vec![(id, [0.0; 3]); bones.len()];
    for i in 0..bones.len() {
        let d = dt.get(i).copied().unwrap_or([0.0; 3]);
        let r = m_of_q(rot.get(i).copied().unwrap_or([0.0, 0.0, 0.0, 1.0]));
        let s = scale.get(i).copied().unwrap_or([1.0; 3]);
        let sm: M3 = [[s[0], 0.0, 0.0], [0.0, s[1], 0.0], [0.0, 0.0, s[2]]];
        let local = mm(&r, &sm);
        w[i] = match bones[i].parent {
            Some(pa) if pa < i => {
                let off = [p[i][0] - p[pa][0] + d[0], p[i][1] - p[pa][1] + d[1], p[i][2] - p[pa][2] + d[2]];
                let (pm, pt) = w[pa];
                let o = mv(&pm, off);
                (mm(&pm, &local), [pt[0] + o[0], pt[1] + o[1], pt[2] + o[2]])
            }
            _ => (local, [p[i][0] * root_pos + d[0], p[i][1] * root_pos + d[1], p[i][2] * root_pos + d[2]]),
        };
    }
    w
}

/// Linear blend skinning with full linear parts: sum of w * (M_b (v - P_b) + W_b); normals by the same M.
pub fn skin_m(bind: &[[f32; 3]], posed: &[(M3, [f32; 3])], skin: &[(u8, f32); 4], v: [f32; 3], n: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let (mut pv, mut pn, mut tw) = ([0f32; 3], [0f32; 3], 0f32);
    for &(b, wt) in skin {
        let b = b as usize;
        if wt <= 0.0 || b >= posed.len() {
            continue;
        }
        let (m, t) = &posed[b];
        let x = mv(m, [v[0] - bind[b][0], v[1] - bind[b][1], v[2] - bind[b][2]]);
        let nn = mv(m, n);
        for k in 0..3 {
            pv[k] += wt * (x[k] + t[k]);
            pn[k] += wt * nn[k];
        }
        tw += wt;
    }
    if tw <= 0.0 {
        return (v, n);
    }
    ([pv[0] / tw, pv[1] / tw, pv[2] / tw], [pn[0] / tw, pn[1] / tw, pn[2] / tw])
}
