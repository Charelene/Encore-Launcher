//! Granny curves (granny_curve.cpp formats 0..18) decoded to knots and controls, and an animation sampled on a
//! skeleton as Granny 2.9.20.1 in FH2's exe does it (EvaluateCurveAtT 0x1ea380, EvaluateCurveAtKnotIndex 0x1ea440,
//! ConstructBSplineBuffers 0x1e9d10, SampleBSpline 0x1f2e30 with its degree-2 samplers 0x1f16b0 / 0x1f1890 /
//! 0x1f1970, EnsureQuaternionContinuity 0x1fbfd0: de Boor's quadratic step, the window repeated past either end,
//! quaternions normalized). A port of avd/curves.go and avd/sample.go; the D4nK16uC15u / D4nK8uC7u tables are
//! FH2-BodyTypeTwo's port/pose.py's.

use std::collections::HashMap;

use crate::granny::file::{Obj, as_obj, floats};
use crate::math::{M4, gmax, mul4};

#[derive(Clone, Debug, Default)]
pub struct Curve {
    pub format: i64,
    pub degree: i64,
    pub dim: usize,
    pub knots: Vec<f64>,
    pub controls: Vec<Vec<f64>>,
    pub identity: bool,
}

const D4N_S: [f64; 16] = [
    1.4142135,
    0.70710677,
    0.35355338,
    0.35355338,
    0.35355338,
    0.17677669,
    0.17677669,
    0.17677669,
    -1.4142135,
    -0.70710677,
    -0.35355338,
    -0.35355338,
    -0.35355338,
    -0.17677669,
    -0.17677669,
    -0.17677669,
];
const D4N_O: [f64; 16] = [
    -0.70710677,
    -0.35355338,
    -0.53033006,
    -0.17677669,
    0.17677669,
    -0.17677669,
    -0.088388346,
    0.0,
    0.70710677,
    0.35355338,
    0.53033006,
    0.17677669,
    -0.17677669,
    0.17677669,
    0.088388346,
    -0.0,
];

fn trunc_float(v: f64) -> f64 {
    f32::from_bits((v as u32) << 16) as f64
}

/// A curve2 object (its CurveData variant); none at all is the identity.
pub fn decode_curve(c: Option<&Obj>, dim: usize) -> Result<Curve, String> {
    let Some(cd) = c.and_then(|c| c.obj("CurveData")) else {
        return Ok(Curve {
            identity: true,
            dim,
            ..Default::default()
        });
    };
    let hn = cd.header_name("CurveDataHeader_").to_string();
    let h = cd.obj(&hn);
    let mut out = Curve {
        format: h.map(|h| h.float("Format")).unwrap_or(0.0) as i64,
        degree: h.map(|h| h.float("Degree")).unwrap_or(0.0) as i64,
        dim,
        ..Default::default()
    };
    let name = hn.strip_prefix("CurveDataHeader_").unwrap_or(&hn).to_string();
    let kc = floats(cd.get("KnotsControls"));
    match out.format {
        2 => out.identity = true,
        3..=5 => {
            let ctl = floats(cd.get("Controls"));
            out.knots = vec![0.0];
            out.controls = vec![ctl.get(..dim).ok_or("curve: too few controls")?.to_vec()];
        }
        1 | 16 => {
            let (k, ctl) = (floats(cd.get("Knots")), floats(cd.get("Controls")));
            if k.is_empty() {
                return Err("curve: no knots".into());
            }
            let per = ctl.len() / k.len();
            for (i, t) in k.iter().enumerate() {
                let v: Vec<f64> = (0..dim).map(|j| if per == 1 { ctl[i] } else { ctl[i * per + j] }).collect();
                out.knots.push(*t);
                out.controls.push(v);
            }
        }
        8 | 9 => {
            let sel = cd.float("ScaleOffsetTableEntries") as i64;
            let inv = cd.float("OneOverKnotScale");
            let (bits, top) = if out.format == 9 { (7, 0x80i64) } else { (15, 0x8000i64) };
            let unit = 1.0 / ((1i64 << bits) - 1) as f64;
            let (mut sc, mut of) = ([0f64; 4], [0f64; 4]);
            for i in 0..4 {
                sc[i] = D4N_S[((sel >> (4 * i)) & 15) as usize] * unit;
                of[i] = D4N_O[((sel >> (4 * i)) & 15) as usize];
            }
            let n = kc.len() / 4;
            let mask = top - 1;
            for i in 0..n {
                let (a, b, cc) = (kc[n + 3 * i] as i64, kc[n + 3 * i + 1] as i64, kc[n + 3 * i + 2] as i64);
                let mut s1 = 0usize;
                if b & top != 0 {
                    s1 |= 2;
                }
                if cc & top != 0 {
                    s1 |= 1;
                }
                let (s2, s3, s4) = ((s1 + 1) & 3, (s1 + 2) & 3, (s1 + 3) & 3);
                let mut q = vec![0f64; 4];
                q[s2] = (a & mask) as f64 * sc[s2] + of[s2];
                q[s3] = (b & mask) as f64 * sc[s3] + of[s3];
                q[s4] = (cc & mask) as f64 * sc[s4] + of[s4];
                let mut d = gmax(0.0, 1.0 - (q[s2] * q[s2] + q[s3] * q[s3] + q[s4] * q[s4])).sqrt();
                if a & top != 0 {
                    d = -d;
                }
                q[s1] = d;
                out.knots.push(kc[i] / inv);
                out.controls.push(q);
            }
        }
        10 | 11 | 17 | 18 => {
            let inv = trunc_float(cd.float("OneOverKnotScaleTrunc"));
            let (sc, of) = (floats(cd.get("ControlScales")), floats(cd.get("ControlOffsets")));
            let per = if name.contains("I1") { 1 } else { 3 };
            let n = kc.len() / (per + 1);
            for i in 0..n {
                let v: Vec<f64> = (0..3)
                    .map(|j| {
                        let x = if per == 3 { kc[n + i * 3 + j] } else { kc[n + i * per] };
                        x * sc[j] + of[j]
                    })
                    .collect();
                out.knots.push(kc[i] / inv);
                out.controls.push(v);
            }
        }
        6 | 7 => {
            let inv = trunc_float(cd.float("OneOverKnotScaleTrunc"));
            let so = floats(cd.get("ControlScaleOffsets"));
            let d = so.len() / 2;
            let n = kc.len() / (d + 1);
            for i in 0..n {
                let v: Vec<f64> = (0..d).map(|j| kc[n + i * d + j] * so[j] + so[d + j]).collect();
                out.knots.push(kc[i] / inv);
                out.controls.push(v);
            }
            out.dim = d;
        }
        f => return Err(format!("Granny curve format {f} ({name}) not decoded")),
    }
    Ok(out)
}

/// Go's sort.Search.
fn search(n: usize, f: impl Fn(usize) -> bool) -> usize {
    let (mut i, mut j) = (0usize, n);
    while i < j {
        let h = (i + j) >> 1;
        if !f(h) { i = h + 1 } else { j = h }
    }
    i
}

impl Curve {
    pub fn eval(&self, t: f64, normalize: bool) -> Option<Vec<f64>> {
        let n = self.knots.len();
        if self.identity || n == 0 {
            return None;
        }
        let dim = self.controls[0].len();
        if n == 1 || self.degree == 0 {
            let i = (search(n, |k| self.knots[k] > t) as i64 - 1).max(0) as usize;
            return Some(self.controls[i].clone());
        }
        let mut i = search(n, |k| self.knots[k] > t) as i64;
        if i >= n as i64 {
            i = n as i64 - 1;
        }
        if i < 1 {
            i = 1;
        }
        let d = self.degree;
        let knot = |j: i64| self.knots[j.clamp(0, n as i64 - 1) as usize];
        let edge = i - d < 0 || i + d > n as i64;
        let mut ctl: Vec<Vec<f64>> = (0..=d)
            .map(|k| self.controls[(i - d + k).clamp(0, n as i64 - 1) as usize].clone())
            .collect();
        if edge && normalize && dim == 4 {
            for k in 1..=d as usize {
                let dot: f64 = (0..4).map(|m| ctl[k - 1][m] * ctl[k][m]).sum();
                if dot < 0.0 {
                    for m in 0..ctl[k].len() {
                        ctl[k][m] = -ctl[k][m];
                    }
                }
            }
        }
        let mut out = vec![0f64; dim];
        match d {
            1 => {
                let a = (t - knot(i - 1)) / (knot(i) - knot(i - 1));
                for m in 0..dim {
                    out[m] = (1.0 - a) * ctl[0][m] + a * ctl[1][m];
                }
            }
            2 => {
                let a = (t - knot(i - 1)) / (knot(i) - knot(i - 1));
                let b = (t - knot(i - 2)) / (knot(i) - knot(i - 2));
                let s = a + b - a * b;
                let cc = (t - knot(i - 1)) / (knot(i + 1) - knot(i - 1)) * a;
                for m in 0..dim {
                    out[m] = (1.0 - s) * ctl[0][m] + (s - cc) * ctl[1][m] + cc * ctl[2][m];
                }
            }
            _ => out.copy_from_slice(&ctl[d as usize][..dim]),
        }
        if normalize && dim == 4 {
            let l = (out[0] * out[0] + out[1] * out[1] + out[2] * out[2] + out[3] * out[3]).sqrt();
            for v in out.iter_mut() {
                *v /= l;
            }
        }
        Some(out)
    }
}

/// A Granny skeleton (rest from its local transforms).
#[derive(Clone, Debug, Default)]
pub struct Skel {
    pub names: Vec<String>,
    pub parent: Vec<i64>,
    pub pos: Vec<[f64; 3]>,
    pub rot: Vec<[f64; 4]>,
    /// InverseWorldTransform
    pub inv_w: Vec<M4>,
    index: HashMap<String, usize>,
}

pub fn skeleton_of(root: &Obj) -> Result<Skel, String> {
    let sk = root.list("Skeletons").first().and_then(as_obj).ok_or("no skeleton")?;
    let mut s = Skel::default();
    for (i, b) in sk.list("Bones").iter().filter_map(as_obj).enumerate() {
        let t = b.obj("Transform").ok_or("bone without transform")?;
        let (p, q) = (floats(t.get("Position")), floats(t.get("Orientation")));
        s.names.push(b.str("Name").to_string());
        s.parent.push(b.float("ParentIndex") as i64);
        s.pos.push([p[0], p[1], p[2]]);
        s.rot.push([q[0], q[1], q[2], q[3]]);
        let mut iw = [0f64; 16];
        for (k, v) in floats(b.get("InverseWorldTransform")).iter().take(16).enumerate() {
            iw[k] = *v;
        }
        s.inv_w.push(iw);
        s.index.insert(s.names[i].clone(), i);
    }
    Ok(s)
}

#[derive(Clone, Debug)]
pub struct Track {
    pub rot: Curve,
    pub pos: Curve,
}

#[derive(Clone, Debug)]
pub struct Anim {
    pub name: String,
    pub duration: f64,
    pub tracks: HashMap<String, Track>,
}

pub fn animation_of(root: &Obj) -> Result<Anim, String> {
    let an = root.list("Animations").first().and_then(as_obj).ok_or("no animation")?;
    let mut a = Anim {
        name: an.str("Name").to_string(),
        duration: an.float("Duration"),
        tracks: HashMap::new(),
    };
    let tg = an.list("TrackGroups").first().and_then(as_obj).ok_or("no track group")?;
    for t in tg.list("TransformTracks").iter().filter_map(as_obj) {
        let r = decode_curve(t.obj("OrientationCurve"), 4)?;
        let p = decode_curve(t.obj("PositionCurve"), 3)?;
        a.tracks.insert(t.str("Name").to_string(), Track { rot: r, pos: p });
    }
    Ok(a)
}

/// A Granny quaternion (x, y, z, w) as a 3x3 for row vectors (v' = v R).
pub fn quat_row(q: [f64; 4]) -> [f64; 9] {
    let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
    let n = (x * x + y * y + z * z + w * w).sqrt();
    let (x, y, z, w) = (x / n, y / n, z / n, w / n);
    let c = [
        1.0 - 2.0 * (y * y + z * z),
        2.0 * (x * y - z * w),
        2.0 * (x * z + y * w),
        2.0 * (x * y + z * w),
        1.0 - 2.0 * (x * x + z * z),
        2.0 * (y * z - x * w),
        2.0 * (x * z - y * w),
        2.0 * (y * z + x * w),
        1.0 - 2.0 * (x * x + y * y),
    ];
    [c[0], c[3], c[6], c[1], c[4], c[7], c[2], c[5], c[8]]
}

pub fn local_m(p: [f64; 3], q: [f64; 4]) -> M4 {
    let r = quat_row(q);
    [r[0], r[1], r[2], 0.0, r[3], r[4], r[5], 0.0, r[6], r[7], r[8], 0.0, p[0], p[1], p[2], 1.0]
}

impl Skel {
    /// A skeleton of these bones at rest at the origin (synth.rs: no Granny file).
    pub fn named(names: &[&str], parent: &[i64]) -> Skel {
        let mut s = Skel::default();
        for (i, n) in names.iter().enumerate() {
            s.names.push(n.to_string());
            s.parent.push(parent[i]);
            s.pos.push([0.0; 3]);
            s.rot.push([0.0, 0.0, 0.0, 1.0]);
            s.inv_w.push(crate::math::IDENT4);
            s.index.insert(n.to_string(), i);
        }
        s
    }

    pub fn index(&self, name: &str) -> i64 {
        self.index.get(name).map(|&i| i as i64).unwrap_or(-1)
    }

    /// Each bone's local position and rotation at time t (the rest transform where the animation has no track).
    pub fn locals(&self, a: Option<&Anim>, t: f64) -> (Vec<[f64; 3]>, Vec<[f64; 4]>) {
        let (mut p, mut r) = (self.pos.clone(), self.rot.clone());
        let Some(a) = a else { return (p, r) };
        for (i, n) in self.names.iter().enumerate() {
            let Some(tr) = a.tracks.get(n) else { continue };
            if let Some(v) = tr.pos.eval(t, false) {
                p[i] = [v[0], v[1], v[2]];
            } else if tr.pos.identity {
                p[i] = [0.0; 3];
            }
            if let Some(v) = tr.rot.eval(t, true) {
                r[i] = [v[0], v[1], v[2], v[3]];
            } else if tr.rot.identity {
                r[i] = [0.0, 0.0, 0.0, 1.0];
            }
        }
        (p, r)
    }

    pub fn world_of(&self, p: &[[f64; 3]], r: &[[f64; 4]]) -> Vec<M4> {
        // parents come first in Granny's skeletons; a later one reads as zero, as in avd
        let mut out: Vec<M4> = vec![[0.0; 16]; self.names.len()];
        for i in 0..self.names.len() {
            let mut l = local_m(p[i], r[i]);
            if self.parent[i] >= 0 {
                l = mul4(&l, &out[self.parent[i] as usize]);
            }
            out[i] = l;
        }
        out
    }

    pub fn world(&self, a: Option<&Anim>, t: f64) -> Vec<M4> {
        let (p, r) = self.locals(a, t);
        self.world_of(&p, &r)
    }
}
