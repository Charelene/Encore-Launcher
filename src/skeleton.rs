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

#[derive(Debug, Clone)]
pub struct Bone {
    pub parent: Option<usize>,
    pub t: [f32; 3],
    pub r: [f32; 3],
}

fn quant(b: &Bits, at: usize) -> Quant {
    let f = |o: usize| f32::from_bits(b.get(at + o, 32) as u32);
    Quant { scale: f(0), off: [f(0x20), f(0x40), f(0x60)], w: [b.get(at + 0x80, 6) as usize, b.get(at + 0x86, 6) as usize, b.get(at + 0x8c, 6) as usize] }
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
        out.push(Bone { parent: if parent >= n { None } else { Some(parent) }, t, r });
        p += per;
    }
    Ok(out)
}

pub type Quat = [f32; 4];

/// Quaternion from three stored components (x, y, z), w = sqrt(1 - |xyz|^2).
pub fn quat(r: [f32; 3]) -> Quat {
    let s = r[0] * r[0] + r[1] * r[1] + r[2] * r[2];
    [r[0], r[1], r[2], (1.0 - s).max(0.0).sqrt()]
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

/// Poses the skeleton: per bone a local rotation (quaternion) and a translation delta added to the bind
/// offset from the parent. Returns world (rotation, position) per bone.
pub fn pose(bones: &[Bone], rot: &[Quat], dt: &[[f32; 3]]) -> Vec<(Quat, [f32; 3])> {
    let p = bind_positions(bones);
    let mut w: Vec<(Quat, [f32; 3])> = vec![([0.0, 0.0, 0.0, 1.0], [0.0; 3]); bones.len()];
    for i in 0..bones.len() {
        let d = dt.get(i).copied().unwrap_or([0.0; 3]);
        let r = rot.get(i).copied().unwrap_or([0.0, 0.0, 0.0, 1.0]);
        w[i] = match bones[i].parent {
            Some(pa) if pa < i => {
                let off = [p[i][0] - p[pa][0] + d[0], p[i][1] - p[pa][1] + d[1], p[i][2] - p[pa][2] + d[2]];
                let (pr, pt) = w[pa];
                let o = qrot(pr, off);
                (qmul(pr, r), [pt[0] + o[0], pt[1] + o[1], pt[2] + o[2]])
            }
            _ => (r, [p[i][0] + d[0], p[i][1] + d[1], p[i][2] + d[2]]),
        };
    }
    w
}

/// Linear blend skinning of one position and normal: sum of w * (R_b (v - P_b) + W_b).
pub fn skin(bind: &[[f32; 3]], posed: &[(Quat, [f32; 3])], skin: &[(u8, f32); 4], v: [f32; 3], n: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let (mut pv, mut pn, mut tw) = ([0f32; 3], [0f32; 3], 0f32);
    for &(b, wt) in skin {
        let b = b as usize;
        if wt <= 0.0 || b >= posed.len() {
            continue;
        }
        let (r, t) = posed[b];
        let local = [v[0] - bind[b][0], v[1] - bind[b][1], v[2] - bind[b][2]];
        let x = qrot(r, local);
        let nn = qrot(r, n);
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
