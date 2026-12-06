//! Vectors, row-vector matrices and the few functions the build needs, with Go's results: the Go reference (avd)
//! is matched bit for bit, so atan2, sin, cos, hypot, max and min follow Go's math package (BSD-style licence,
//! Copyright The Go Authors: atan.go/atan2.go (from Cephes), sin.go (from Cephes), hypot_amd64.s, dim.go), and
//! the half-float conversions are avd's (halfToFloatBits from FH2-BodyTypeTwo's gotool/fh3.go, toF16 from
//! FH2-BodyTypeTwo's gotool/geo.go). V3 and M4 are avd/geo.go's (from FH2-BodyTypeTwo's gotool/geo.go).
//!
//! Go's licence is in third_party/go/LICENSE; Setup, the portable zip and the AppImage carry it as licenses/Go.txt. Go's atan.go
//! and sin.go take their polynomials and reductions from Stephen L. Moshier's Cephes Math Library (atan.c, sin.c), whose readme
//! (as Go's sources quote it) lets the code be used freely, with no support or guarantee.

use std::ops::{Add, Mul, Sub};

pub const PI: f64 = std::f64::consts::PI;
const PI_2: f64 = f64::from_bits(0x3ff921fb54442d18);
const PI_4: f64 = f64::from_bits(0x3fe921fb54442d18);
const FOUR_OVER_PI: f64 = f64::from_bits(0x3ff45f306dc9c883);

/// Go's math.Max.
pub fn gmax(x: f64, y: f64) -> f64 {
    if x == f64::INFINITY || y == f64::INFINITY {
        return f64::INFINITY;
    }
    if x.is_nan() || y.is_nan() {
        return f64::NAN;
    }
    if x == 0.0 && x == y {
        return if x.is_sign_negative() { y } else { x };
    }
    if x > y { x } else { y }
}

/// Go's math.Min.
pub fn gmin(x: f64, y: f64) -> f64 {
    if x == f64::NEG_INFINITY || y == f64::NEG_INFINITY {
        return f64::NEG_INFINITY;
    }
    if x.is_nan() || y.is_nan() {
        return f64::NAN;
    }
    if x == 0.0 && x == y {
        return if x.is_sign_negative() { x } else { y };
    }
    if x < y { x } else { y }
}

fn xatan(x: f64) -> f64 {
    const P0: f64 = -8.750608600031904122785e-01;
    const P1: f64 = -1.615753718733365076637e+01;
    const P2: f64 = -7.500855792314704667340e+01;
    const P3: f64 = -1.228866684490136173410e+02;
    const P4: f64 = -6.485021904942025371773e+01;
    const Q0: f64 = 2.485846490142306297962e+01;
    const Q1: f64 = 1.650270098316988542046e+02;
    const Q2: f64 = 4.328810604912902668951e+02;
    const Q3: f64 = 4.853903996359136964868e+02;
    const Q4: f64 = 1.945506571482613964425e+02;
    let mut z = x * x;
    z = z * ((((P0 * z + P1) * z + P2) * z + P3) * z + P4) / (((((z + Q0) * z + Q1) * z + Q2) * z + Q3) * z + Q4);
    x * z + x
}

fn satan(x: f64) -> f64 {
    const MOREBITS: f64 = 6.123233995736765886130e-17;
    const HALF_MOREBITS: f64 = f64::from_bits(0x3c81a62633145c07);
    const TAN3PIO8: f64 = 2.41421356237309504880;
    if x <= 0.66 {
        return xatan(x);
    }
    if x > TAN3PIO8 {
        return PI_2 - xatan(1.0 / x) + MOREBITS;
    }
    PI_4 + xatan((x - 1.0) / (x + 1.0)) + HALF_MOREBITS
}

pub fn atan(x: f64) -> f64 {
    if x == 0.0 {
        return x;
    }
    if x > 0.0 { satan(x) } else { -satan(-x) }
}

/// Go's math.Atan2.
pub fn atan2(y: f64, x: f64) -> f64 {
    if y.is_nan() || x.is_nan() {
        return f64::NAN;
    }
    if y == 0.0 {
        if x >= 0.0 && !x.is_sign_negative() {
            return 0f64.copysign(y);
        }
        return PI.copysign(y);
    }
    if x == 0.0 {
        return PI_2.copysign(y);
    }
    if x.is_infinite() {
        if x > 0.0 {
            return if y.is_infinite() { PI_4.copysign(y) } else { 0f64.copysign(y) };
        }
        return if y.is_infinite() { (3.0 * PI / 4.0).copysign(y) } else { PI.copysign(y) };
    }
    if y.is_infinite() {
        return PI_2.copysign(y);
    }
    let q = atan(y / x);
    if x < 0.0 {
        if q <= 0.0 {
            return q + PI;
        }
        return q - PI;
    }
    q
}

const SIN: [f64; 6] = [
    1.58962301576546568060e-10,
    -2.50507477628578072866e-8,
    2.75573136213857245213e-6,
    -1.98412698295895385996e-4,
    8.33333333332211858878e-3,
    -1.66666666666666307295e-1,
];
const COS: [f64; 6] = [
    -1.13585365213876817300e-11,
    2.08757008419747316778e-9,
    -2.75573141792967388112e-7,
    2.48015872888517045348e-5,
    -1.38888888888730564116e-3,
    4.16666666666665929218e-2,
];
const PI4A: f64 = 7.85398125648498535156e-1;
const PI4B: f64 = 3.77489470793079817668e-8;
const PI4C: f64 = 2.69515142907905952645e-15;

fn reduce(x: f64) -> (u64, f64) {
    // the build's angles are far below Go's 1<<29 threshold for Payne-Hanek reduction
    assert!(x < (1u64 << 29) as f64, "angle too large");
    let mut j = (x * FOUR_OVER_PI) as u64;
    let mut y = j as f64;
    if j & 1 == 1 {
        j += 1;
        y += 1.0;
    }
    j &= 7;
    (j, ((x - y * PI4A) - y * PI4B) - y * PI4C)
}

fn sin_poly(z: f64, zz: f64) -> f64 {
    z + z * zz * ((((((SIN[0] * zz) + SIN[1]) * zz + SIN[2]) * zz + SIN[3]) * zz + SIN[4]) * zz + SIN[5])
}

fn cos_poly(zz: f64) -> f64 {
    1.0 - 0.5 * zz + zz * zz * ((((((COS[0] * zz) + COS[1]) * zz + COS[2]) * zz + COS[3]) * zz + COS[4]) * zz + COS[5])
}

/// Go's math.Cos.
pub fn cos(x: f64) -> f64 {
    if x.is_nan() || x.is_infinite() {
        return f64::NAN;
    }
    let mut sign = false;
    let (mut j, z) = reduce(x.abs());
    if j > 3 {
        j -= 4;
        sign = !sign;
    }
    if j > 1 {
        sign = !sign;
    }
    let zz = z * z;
    let y = if j == 1 || j == 2 { sin_poly(z, zz) } else { cos_poly(zz) };
    if sign { -y } else { y }
}

/// Go's math.Sin.
pub fn sin(x: f64) -> f64 {
    if x == 0.0 || x.is_nan() {
        return x;
    }
    if x.is_infinite() {
        return f64::NAN;
    }
    let mut sign = false;
    let mut x = x;
    if x < 0.0 {
        x = -x;
        sign = true;
    }
    let (mut j, z) = reduce(x);
    if j > 3 {
        sign = !sign;
        j -= 4;
    }
    let zz = z * z;
    let y = if j == 1 || j == 2 { cos_poly(zz) } else { sin_poly(z, zz) };
    if sign { -y } else { y }
}

/// Go's math.Hypot on amd64 (hypot_amd64.s): max * sqrt(1 + (min/max)^2).
pub fn hypot(p: f64, q: f64) -> f64 {
    let (p, q) = (p.abs(), q.abs());
    if p.is_infinite() || q.is_infinite() {
        return f64::INFINITY;
    }
    if p.is_nan() || q.is_nan() {
        return f64::NAN;
    }
    if p == 0.0 && q == 0.0 {
        return 0.0;
    }
    let (hi, lo) = if p > q { (p, q) } else { (q, p) };
    let r = lo / hi;
    hi * (r * r + 1.0).sqrt()
}

pub fn half_to_float_bits(h: u16) -> u32 {
    let (s, mut e, mut f) = ((h >> 15) as u32 & 1, (h >> 10) as u32 & 0x1f, h as u32 & 0x3ff);
    match (e, f) {
        (0, 0) => s << 31,
        (0, _) => {
            while f & 0x400 == 0 {
                f <<= 1;
                e = e.wrapping_sub(1);
            }
            e = e.wrapping_add(1);
            f &= 0x3ff;
            s << 31 | (e.wrapping_add(112)) << 23 | f << 13
        }
        (31, _) => s << 31 | 0xff << 23 | f << 13,
        _ => s << 31 | (e + 112) << 23 | f << 13,
    }
}

pub fn f16(u: u16) -> f64 {
    f32::from_bits(half_to_float_bits(u)) as f64
}

/// avd's toF16 (rounds on the first dropped bit).
pub fn to_f16(f: f64) -> u16 {
    let b = (f as f32).to_bits();
    let s = (b >> 16) as u16 & 0x8000;
    let e = ((b >> 23) & 0xff) as i32 - 127 + 15;
    let mut m = b & 0x7f_ffff;
    if e <= 0 {
        if e < -10 {
            return s;
        }
        m |= 0x80_0000;
        let sh = (14 - e) as u32;
        let mut h = (m >> sh) as u16;
        if (m >> (sh - 1)) & 1 != 0 {
            h = h.wrapping_add(1);
        }
        return s | h;
    }
    if e >= 31 {
        return s | 0x7c00;
    }
    let mut h = s | (e as u16) << 10 | (m >> 13) as u16;
    if m & 0x1000 != 0 {
        h = h.wrapping_add(1);
    }
    h
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V3(pub [f64; 3]);

impl V3 {
    pub const ZERO: V3 = V3([0.0; 3]);
    pub fn new(x: f64, y: f64, z: f64) -> V3 {
        V3([x, y, z])
    }
    pub fn dot(self, b: V3) -> f64 {
        self.0[0] * b.0[0] + self.0[1] * b.0[1] + self.0[2] * b.0[2]
    }
    pub fn cross(self, b: V3) -> V3 {
        let (a, b) = (self.0, b.0);
        V3([a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]])
    }
    pub fn len(self) -> f64 {
        self.dot(self).sqrt()
    }
    pub fn norm(self) -> V3 {
        let l = self.len();
        if l < 1e-12 { self } else { self * (1.0 / l) }
    }
    pub fn x(self) -> f64 {
        self.0[0]
    }
    pub fn y(self) -> f64 {
        self.0[1]
    }
    pub fn z(self) -> f64 {
        self.0[2]
    }
}

impl std::ops::Index<usize> for V3 {
    type Output = f64;
    fn index(&self, i: usize) -> &f64 {
        &self.0[i]
    }
}

impl std::ops::IndexMut<usize> for V3 {
    fn index_mut(&mut self, i: usize) -> &mut f64 {
        &mut self.0[i]
    }
}

impl Add for V3 {
    type Output = V3;
    fn add(self, b: V3) -> V3 {
        V3([self.0[0] + b.0[0], self.0[1] + b.0[1], self.0[2] + b.0[2]])
    }
}

impl Sub for V3 {
    type Output = V3;
    fn sub(self, b: V3) -> V3 {
        V3([self.0[0] - b.0[0], self.0[1] - b.0[1], self.0[2] - b.0[2]])
    }
}

impl Mul<f64> for V3 {
    type Output = V3;
    fn mul(self, s: f64) -> V3 {
        V3([self.0[0] * s, self.0[1] * s, self.0[2] * s])
    }
}

/// Row-major, row vectors: p' = p M, translation in row 3.
pub type M4 = [f64; 16];

pub const IDENT4: M4 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

pub fn mul4(a: &M4, b: &M4) -> M4 {
    let mut o = [0.0; 16];
    for r in 0..4 {
        for c in 0..4 {
            for k in 0..4 {
                o[r * 4 + c] += a[r * 4 + k] * b[k * 4 + c];
            }
        }
    }
    o
}

pub fn point(a: &M4, p: V3) -> V3 {
    let p = p.0;
    V3([
        p[0] * a[0] + p[1] * a[4] + p[2] * a[8] + a[12],
        p[0] * a[1] + p[1] * a[5] + p[2] * a[9] + a[13],
        p[0] * a[2] + p[1] * a[6] + p[2] * a[10] + a[14],
    ])
}

pub fn dir(a: &M4, p: V3) -> V3 {
    let p = p.0;
    V3([
        p[0] * a[0] + p[1] * a[4] + p[2] * a[8],
        p[0] * a[1] + p[1] * a[5] + p[2] * a[9],
        p[0] * a[2] + p[1] * a[6] + p[2] * a[10],
    ])
}

/// The inverse of an affine row-vector matrix.
pub fn inv4(a: &M4) -> M4 {
    let m = [[a[0], a[1], a[2]], [a[4], a[5], a[6]], [a[8], a[9], a[10]]];
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    let mut inv = [[0.0; 3]; 3];
    inv[0][0] = (m[1][1] * m[2][2] - m[1][2] * m[2][1]) / det;
    inv[0][1] = (m[0][2] * m[2][1] - m[0][1] * m[2][2]) / det;
    inv[0][2] = (m[0][1] * m[1][2] - m[0][2] * m[1][1]) / det;
    inv[1][0] = (m[1][2] * m[2][0] - m[1][0] * m[2][2]) / det;
    inv[1][1] = (m[0][0] * m[2][2] - m[0][2] * m[2][0]) / det;
    inv[1][2] = (m[0][2] * m[1][0] - m[0][0] * m[1][2]) / det;
    inv[2][0] = (m[1][0] * m[2][1] - m[1][1] * m[2][0]) / det;
    inv[2][1] = (m[0][1] * m[2][0] - m[0][0] * m[2][1]) / det;
    inv[2][2] = (m[0][0] * m[1][1] - m[0][1] * m[1][0]) / det;
    let mut o = [0.0; 16];
    for r in 0..3 {
        for c in 0..3 {
            o[r * 4 + c] = inv[r][c];
        }
    }
    let t = [a[12], a[13], a[14]];
    for c in 0..3 {
        o[12 + c] = -(t[0] * inv[0][c] + t[1] * inv[1][c] + t[2] * inv[2][c]);
    }
    o[15] = 1.0;
    o
}

pub fn pos(m: &M4) -> V3 {
    V3([m[12], m[13], m[14]])
}

/// 3x3, column vectors.
pub type M3 = [f64; 9];

pub const IDENT3: M3 = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

pub fn mv3(m: &M3, v: V3) -> V3 {
    let v = v.0;
    V3([
        m[0] * v[0] + m[1] * v[1] + m[2] * v[2],
        m[3] * v[0] + m[4] * v[1] + m[5] * v[2],
        m[6] * v[0] + m[7] * v[1] + m[8] * v[2],
    ])
}

pub fn mm3(a: &M3, b: &M3) -> M3 {
    let mut o = [0.0; 9];
    for r in 0..3 {
        for c in 0..3 {
            for k in 0..3 {
                o[r * 3 + c] += a[r * 3 + k] * b[k * 3 + c];
            }
        }
    }
    o
}

pub fn tr3(a: &M3) -> M3 {
    [a[0], a[3], a[6], a[1], a[4], a[7], a[2], a[5], a[8]]
}

/// A row-vector matrix's rotation as a column-vector 3x3 (its transpose).
pub fn rot_of(m: &M4) -> M3 {
    [m[0], m[4], m[8], m[1], m[5], m[9], m[2], m[6], m[10]]
}

pub fn col_to_row(r: &M3, p: V3) -> M4 {
    [
        r[0], r[3], r[6], 0.0, r[1], r[4], r[7], 0.0, r[2], r[5], r[8], 0.0, p.0[0], p.0[1], p.0[2], 1.0,
    ]
}

/// The rotation (column vectors) turning unit u onto unit v.
pub fn rot_to(u: V3, v: V3) -> M3 {
    let c = u.dot(v);
    let ax = u.cross(v);
    let s = ax.len();
    if s < 1e-9 {
        if c > 0.0 {
            return IDENT3;
        }
        // opposite: half a turn about an axis across u (the cross with the basis axis u is least along), as avrig.c rot_to
        let o = if u.0[0].abs() < 0.9 {
            u.cross(V3::new(1.0, 0.0, 0.0))
        } else {
            u.cross(V3::new(0.0, 1.0, 0.0))
        };
        return axis_angle(o * (1.0 / o.len()), atan2(0.0, -1.0));
    }
    axis_angle(ax * (1.0 / s), atan2(s, c))
}

pub fn axis_angle(k: V3, a: f64) -> M3 {
    let (c, s) = (cos(a), sin(a));
    let t = 1.0 - c;
    let (x, y, z) = (k.0[0], k.0[1], k.0[2]);
    [
        t * x * x + c,
        t * x * y - s * z,
        t * x * z + s * y,
        t * x * y + s * z,
        t * y * y + c,
        t * y * z - s * x,
        t * x * z - s * y,
        t * y * z + s * x,
        t * z * z + c,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// u turned onto v, also when they point opposite ways (a straight arm swung back), which once gave no turn at all.
    #[test]
    fn rot_to_turns_u_onto_v_even_opposite() {
        let x = V3::new(1.0, 0.0, 0.0);
        for (u, v) in [
            (x, V3::new(0.0, 1.0, 0.0)),
            (x, V3::new(-1.0, 0.0, 0.0)),
            (V3::new(0.0, 0.6, 0.8), V3::new(0.0, -0.6, -0.8)),
            (x, x),
        ] {
            let got = mv3(&rot_to(u, v), u);
            assert!((got - v).len() < 1e-9, "{u:?} -> {got:?}, not {v:?}");
        }
    }

    #[test]
    fn the_constants_are_gos() {
        // printed by Go 1.2x: math.Float64bits(4/math.Pi), Pi/2, Pi/4
        assert_eq!(PI.to_bits(), 0x400921fb54442d18);
        assert_eq!(PI_2.to_bits(), std::f64::consts::FRAC_PI_2.to_bits());
        assert_eq!(PI_4.to_bits(), std::f64::consts::FRAC_PI_4.to_bits());
    }

    #[test]
    fn half_floats_round_trip() {
        for v in [0.0, 1.0, -2.5, 0.000061, 65504.0, 0.333] {
            let h = to_f16(v);
            assert!((f16(h) - v).abs() <= v.abs() / 1000.0 + 1e-7, "{v} -> {}", f16(h));
        }
    }
}
