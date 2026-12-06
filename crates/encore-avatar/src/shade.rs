//! Textured software render of avatar parts, with the colour and light math of the avatar library's own pixel
//! shaders (AvatarEditor.xex, disassembled with `avdump shaders`):
//!
//!   shader_body_opaque_ps   tint   = I.r*CustomColor1 + I.g*CustomColor2 + I.b*CustomColor3   (I = s_intensityTex)
//!                           albedo = lerp(lerp(s_colourTex, tint, I.a), s_decalTex, decal.a) * vertex colour
//!   shader_body_shiny_*     the same without the decal, plus s_envmap * Reflectivity (c214), the map looked up
//!                           with the view-space normal as a sphere map: (n.x / 2 + 1/2, 1/2 - n.y / 2)
//!   shader_body_transparent_* the same, with Transparency (c213) on accessories; lenses and gems blend (see
//!                           `albedo`)
//!   shader_head_opaque_ps   c = lerp(SkinTone, F.r*SkinFeature1Tone + F.g*SkinFeature2Tone + F.b*SkinTone, F.a)
//!                           then, each as lerp(c, T.r*Tone + T.g + T.b*SkinTone, T.a), in this order:
//!                           eye shadow (r*EyeShadowTone only), mouth, eyes (iris), facial hair, eyebrows;
//!                           albedo = c * vertex colour
//!   all then light:         albedo * (ambientColour + sum of sat(N.L_i) * lightColour_i, three lights, the first
//!                           shadowed) + pow(1 - sat(N.V), rimLightColour.w) * rimLightColour.rgb (+ reflection)
//! N.V uses the view vector from the point to the eye (the vertex shader passes the view-space position); this
//! software renderer is orthographic, so V is (0, 0, 1). The light rig is a renderer's own (`Rig::library`), the
//! rim colour each material's c5 as XAM's loader fills it (`avatar::skin_rim`), the environment map the part's
//! own texture on semantic 4. No shadow map.

use std::sync::Arc;

mod camera;
pub use camera::{render_camera, render_camera_region, Camera};

#[derive(Clone)]
pub struct Tex {
    pub w: usize,
    pub h: usize,
    pub rgba: Arc<Vec<u8>>,
    /// Outside 0..1: clamp to transparent black (face layers) instead of wrapping.
    pub border: bool,
    /// Slices stored one after another in `rgba` (face layers keep every expression slice; the software
    /// renderer uses the first).
    pub layers: usize,
}

/// Every byte as the unit number it stands for, `b / 255.0`, divided once here rather than 16 times for each sample of a texture.
const UNIT: [f32; 256] = {
    let mut t = [0.0f32; 256];
    let mut b = 0;
    while b < 256 {
        t[b] = b as f32 / 255.0;
        b += 1;
    }
    t
};

/// `i` wrapped into `0..n` (Euclid's remainder, which it is only when `i` is outside).
#[inline]
fn wrapped(i: i64, n: usize) -> usize {
    if i >= 0 && i < n as i64 {
        i as usize
    } else {
        i.rem_euclid(n as i64) as usize
    }
}

/// `x.floor()`, the same number every time (the sign of a zero too), without the library call, which took 9 ns on this PC in
/// `live_bench --micro` where these few instructions take about one: for a number that fits an i32 the cast, which truncates towards
/// zero, does the work; NaN, the infinities and the very large (all whole numbers) are left to the library.
#[inline]
fn floor(x: f32) -> f32 {
    if x.abs() >= 2_147_483_648.0 || x.is_nan() {
        return x.floor();
    }
    let t = x as i32 as f32;
    if t == x {
        x
    } else if t > x {
        t - 1.0
    } else {
        t
    }
}

/// `x.ceil()` as `floor` has it.
#[inline]
fn ceil(x: f32) -> f32 {
    if x.abs() >= 2_147_483_648.0 || x.is_nan() {
        return x.ceil();
    }
    let t = x as i32 as f32;
    if t == x {
        x
    } else if t < x {
        t + 1.0
    } else if t == 0.0 {
        -0.0
    } else {
        t
    }
}

/// `x.powf(y)` for the rim light's `0 <= x <= 1` and `0 <= y <= 64`, the same to within a unit or two of the last place of the library's
/// (the test holds it to that; it is the library's answer that differs from one system's C runtime to the next by as much): the library's
/// float power goes through the C runtime's double one, which took 90 to 200 ns on this PC in `live_bench --micro`, the most of what a
/// shaded sample costs after its texture taps, where a logarithm by the series of 2 atanh and an exponent by Taylor's, both in double
/// precision to about 1e-14, are a few dozen operations and no call. What is not in that range (or would come out below a float's
/// smallest normal number) is the library's.
#[inline]
fn pow(x: f32, y: f32) -> f32 {
    if !(x > 1e-30 && x <= 1.0 && (0.0..=64.0).contains(&y)) {
        return x.powf(y);
    }
    // ln x = e ln 2 + ln m, with m in [1/sqrt 2, sqrt 2): ln m = 2 atanh t, t = (m - 1) / (m + 1), |t| < 0.172
    let bits = (x as f64).to_bits();
    let mut e = ((bits >> 52) & 0x7ff) as i32 - 1023;
    let mut m = f64::from_bits((bits & 0x000f_ffff_ffff_ffff) | (1023u64 << 52));
    if m > std::f64::consts::SQRT_2 {
        m *= 0.5;
        e += 1;
    }
    let t = (m - 1.0) / (m + 1.0);
    let t2 = t * t;
    // 2 atanh t = 2 t (1 + t^2 (1/3 + t^2 (1/5 + ... + t^2 (1/15 + t^2 / 17)))), the inside out
    let mut s = 1.0 / 17.0;
    for c in [1.0 / 15.0, 1.0 / 13.0, 1.0 / 11.0, 1.0 / 9.0, 1.0 / 7.0, 1.0 / 5.0, 1.0 / 3.0] {
        s = c + t2 * s;
    }
    let ln_m = 2.0 * t * (1.0 + t2 * s);
    // e^z with z = y ln x <= 0: z = n ln 2 + w, |w| <= ln 2 / 2, e^w by its series to w^12, and 2^n put into the exponent
    let z = y as f64 * (e as f64 * std::f64::consts::LN_2 + ln_m);
    if z < -87.0 {
        return x.powf(y);
    }
    let n = floor_f64(z * std::f64::consts::LOG2_E + 0.5);
    let w = z - n * std::f64::consts::LN_2;
    // 1 + w (1 + w/2 (1 + w/3 (... (1 + w/12)))), the inside out
    let mut series = 1.0;
    for r in RECIPROCALS.iter().rev() {
        series = 1.0 + series * w * r;
    }
    (series * f64::from_bits(((n as i64 + 1023) as u64) << 52)) as f32
}

/// 1/1 to 1/12, for the series of `pow`'s exponent.
const RECIPROCALS: [f64; 12] = [
    1.0,
    1.0 / 2.0,
    1.0 / 3.0,
    1.0 / 4.0,
    1.0 / 5.0,
    1.0 / 6.0,
    1.0 / 7.0,
    1.0 / 8.0,
    1.0 / 9.0,
    1.0 / 10.0,
    1.0 / 11.0,
    1.0 / 12.0,
];

/// `x.floor()` for the double precision `pow` works in, for `|x|` well within an i64.
#[inline]
fn floor_f64(x: f64) -> f64 {
    let t = x as i64 as f64;
    if t > x {
        t - 1.0
    } else {
        t
    }
}

impl Tex {
    /// Bilinear, wrapping (or a transparent border); returns RGBA in 0..1.
    pub fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let x = u * self.w as f32 - 0.5;
        let y = v * self.h as f32 - 0.5;
        let (x0, y0) = (floor(x), floor(y));
        let (fx, fy) = (x - x0, y - y0);
        let (xi, yi) = (x0 as i64, y0 as i64);
        let texel = |o: usize| {
            let px = &self.rgba[o..o + 4];
            [UNIT[px[0] as usize], UNIT[px[1] as usize], UNIT[px[2] as usize], UNIT[px[3] as usize]]
        };
        let (a, b, c, d) = if xi >= 0 && yi >= 0 && xi < self.w as i64 - 1 && yi < self.h as i64 - 1 {
            // all four texels are in the texture (nearly always): read them where they lie
            let o = (yi as usize * self.w + xi as usize) * 4;
            let row = self.w * 4;
            (texel(o), texel(o + 4), texel(o + row), texel(o + row + 4))
        } else {
            let at = |xi: i64, yi: i64| {
                if self.border && (xi < 0 || yi < 0 || xi >= self.w as i64 || yi >= self.h as i64) {
                    return [0.0; 4];
                }
                texel((wrapped(yi, self.h) * self.w + wrapped(xi, self.w)) * 4)
            };
            (at(xi, yi), at(xi + 1, yi), at(xi, yi + 1), at(xi + 1, yi + 1))
        };
        [0, 1, 2, 3].map(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy)
    }
}

#[derive(Clone)]
pub struct Vert {
    pub pos: [f32; 3],
    pub nrm: [f32; 3],
    pub uv: Vec<[f32; 2]>,
    pub col: [f32; 3],
    pub alpha: f32,
    /// Skin: up to four (bone, weight) pairs from the packed fields at +0x10 (weights) and +0x14 (bones).
    pub skin: [(u8, f32); 4],
}

#[derive(Clone)]
pub enum Mat {
    Body {
        colour: Option<Tex>,
        intensity: Option<Tex>,
        decal: Option<Tex>,
        cc: [[f32; 3]; 3],
        /// Reflectivity (c214): present, a shiny shader (2, 3).
        reflect: Option<f32>,
        /// Transparency (c213): present, a transparent shader (1, 3).
        transparency: Option<f32>,
        /// The sphere map of the shiny shaders.
        env: Option<Tex>,
        /// c5: rim colour and power.
        rim: [f32; 4],
    },
    /// Textures by head sampler: 0 skin features, 1 facial hair, 2 eyebrows, 3 eyes, 4 mouth, 5 eye shadow.
    /// Tones: the manifest's nine colours in order (skin, hair, mouth, iris, eyebrows, eye shadow, facial hair,
    /// feature 1, feature 2).
    /// `side`: the head sub-mesh, 0 the x >= 0 half (eyebrow 0x07, eye 0x09), 1 the other (0x08, 0x0A); the
    /// expressions pick eyebrow and eye slices per side.
    Head {
        tex: [Option<Tex>; 6],
        tones: [[f32; 3]; 9],
        side: u8,
        rim: [f32; 4],
    },
}

impl Mat {
    fn transparent(&self) -> bool {
        matches!(self, Mat::Body { transparency: Some(_), .. })
    }
}

#[derive(Clone)]
pub struct Part {
    pub verts: Vec<Vert>,
    pub tris: Vec<[u32; 3]>,
    pub mat: Mat,
    pub mask: u32,
}

/// The parts as they are drawn, without what draws nothing: an intensity, decal or face layer whose first slice has no alpha anywhere
/// (a garment with no custom colour, a decal that is not there) blends nothing in (`albedo` mixes a layer in by its alpha), so it is left
/// out, and with it the taps of its texture and the texture coordinates that only it reads. The pictures are the same, sample for sample,
/// for what the three or six taps of each sample cost: a figure's garments mostly have one layer that does anything.
pub fn without_empty_layers(parts: &[Part]) -> Vec<Part> {
    let empty = |t: &Option<Tex>| {
        t.as_ref().is_some_and(|t| {
            let first = t.rgba.get(..t.w * t.h * 4).unwrap_or(&t.rgba);
            first.as_chunks::<4>().0.iter().all(|p| p[3] == 0)
        })
    };
    parts
        .iter()
        .map(|p| {
            let mut q = p.clone();
            // the texture coordinate sets the layers that are left read: colour 0, intensity 1, decal 2 (a shiny material has no decal),
            // and a face layer its own slot's
            let mut used = [false; 6];
            match &mut q.mat {
                Mat::Body {
                    colour,
                    intensity,
                    decal,
                    reflect,
                    ..
                } => {
                    if empty(intensity) {
                        *intensity = None;
                    }
                    if empty(decal) {
                        *decal = None;
                    }
                    used[0] = colour.is_some();
                    used[1] = intensity.is_some();
                    used[2] = decal.is_some() && reflect.is_none();
                }
                Mat::Head { tex, .. } => {
                    for (slot, t) in tex.iter_mut().enumerate() {
                        if empty(t) {
                            *t = None;
                        }
                        used[slot] = t.is_some();
                    }
                }
            }
            let sets = used.iter().rposition(|u| *u).map_or(0, |last| last + 1);
            for v in q.verts.iter_mut() {
                v.uv.truncate(sets);
            }
            q
        })
        .collect()
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// Surface colour and alpha before lighting.
pub fn albedo(m: &Mat, uv: &[[f32; 2]], col: [f32; 3], valpha: f32) -> [f32; 4] {
    let tap = |t: &Option<Tex>, k: usize| -> [f32; 4] {
        match (t, uv.get(k)) {
            (Some(t), Some(c)) => t.sample(c[0], c[1]),
            _ => [0.0; 4],
        }
    };
    let (c, a) = match m {
        Mat::Body {
            colour,
            intensity,
            decal,
            cc,
            reflect,
            transparency,
            ..
        } => {
            let base = match colour {
                Some(_) => tap(colour, 0),
                None => [1.0; 4],
            };
            let i = tap(intensity, 1);
            let tint = [0, 1, 2].map(|k| i[0] * cc[0][k] + i[1] * cc[1][k] + i[2] * cc[2][k]);
            let mut c = lerp3([base[0], base[1], base[2]], tint, i[3]);
            // The shiny shaders bind the environment map where the others bind the decal.
            if reflect.is_none() {
                let d = tap(decal, 2);
                c = lerp3(c, [d[0], d[1], d[2]], d[3]);
            }
            // Texture alpha times vertex alpha; the transparent shaders finish the alpha after lighting.
            let a = match transparency {
                Some(_) => base[3] * valpha,
                None => 1.0,
            };
            (c, a)
        }
        Mat::Head { tex, tones, .. } => {
            let st = tones[0];
            let f = tap(&tex[0], 0);
            let feat = [0, 1, 2].map(|k| f[0] * tones[7][k] + f[1] * tones[8][k] + f[2] * st[k]);
            let mut c = lerp3(st, feat, f[3]);
            let es = tap(&tex[5], 5);
            c = lerp3(c, [0, 1, 2].map(|k| es[0] * tones[5][k]), es[3]);
            for (slot, tone) in [(4usize, 2usize), (3, 3), (1, 6), (2, 4)] {
                let t = tap(&tex[slot], slot);
                let layer = [0, 1, 2].map(|k| t[0] * tones[tone][k] + t[1] + t[2] * st[k]);
                c = lerp3(c, layer, t[3]);
            }
            (c, 1.0)
        }
    };
    [c[0] * col[0], c[1] * col[1], c[2] * col[2], a]
}

/// The lights, in view space (x right, y up, z towards the viewer), as the avatar library fills the pixel
/// shader's constants (FUN_9214c1d8): c0/c1 the editor's light, c2/c3 and c100/c101 two fixed library lights,
/// c4 the ambient. The rim (c5) is each material's own.
#[derive(Clone)]
pub struct Rig {
    pub dirs: [[f32; 3]; 3],
    pub cols: [[f32; 3]; 3],
    pub ambient: [f32; 3],
}

fn norm(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
    [v[0] / l, v[1] / l, v[2] / l]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// A renderer's light direction as it starts (0x92141238 copies 0x92018490 and, for the editor's coordinate
/// system, negates z with 0x92001cd0), in the console's world: left-handed, z away from the camera.
pub const LIGHT_DIR: [f32; 3] = [-0.5, -0.6123, 0.6123];

impl Rig {
    /// The rig for a light 1 shining along `dir` (the console's world; the library writes normalize(-dir x View)
    /// to the shader, 0x9214c1d8, and the editor's camera has no rotation, so that is -dir with z negated for
    /// this right-handed space; a reflected view reflects it) with light 1 (colour 0.4, 0x92018480) and the
    /// ambient (0.55, 0x920184a0) times 1 - t; light 2 (0.2, 0.1, 0.05) along (0.342, 0, 0.94) and light 3
    /// (0.1, 0.1, 0.2) along (1, 0, 0), the library's own, fixed to the camera.
    pub fn along(dir: [f32; 3], t: f32) -> Rig {
        let l1 = norm([-dir[0], -dir[1], -dir[2]]);
        let k = 1.0 - t;
        Rig {
            dirs: [[l1[0], l1[1], -l1[2]], norm([0.342, 0.0, -0.94]), [1.0, 0.0, 0.0]],
            cols: [[0.4 * k; 3], [0.2, 0.1, 0.05], [0.1, 0.1, 0.2]],
            ambient: [0.55 * k; 3],
        }
    }

    /// The start screen's rig (FUN_920af4c0, the only code that sets a model's light: renderer +0x68 at
    /// 0x920afa38): the default direction turned by a + 0.025 about y, for a camera at horizontal angle `a`
    /// around the avatar (radians), dimmed by `t`.
    pub fn console(a: f32, t: f32) -> Rig {
        let (s, c) = (a + 0.025).sin_cos();
        let d = LIGHT_DIR;
        Rig::along([d[0] * c + d[2] * s, d[1], -d[0] * s + d[2] * c], t)
    }

    /// A renderer's own light, which every model but the lineup's keeps: the editor's avatar and the previews.
    pub fn library() -> Rig {
        Rig::along(LIGHT_DIR, 0.0)
    }
}

impl Default for Rig {
    fn default() -> Rig {
        Rig::library()
    }
}

/// Lit colour and alpha of a surface point with view-space normal `n` (the avatar pixel shaders): albedo times
/// (ambient + the three lights) plus the material's rim, plus the sphere-mapped reflection on shiny parts. The
/// transparent shaders' alpha is (1 - Transparency) x texture alpha x vertex alpha + the lights' blue + rim
/// blue (+ the reflection's blue), as their microcode computes it.
fn light(rig: &Rig, m: &Mat, alb: [f32; 4], n: [f32; 3]) -> ([f32; 3], f32) {
    let mut l = [0.0f32; 3];
    for i in 0..3 {
        let d = dot(n, rig.dirs[i]).clamp(0.0, 1.0);
        for k in 0..3 {
            l[k] += d * rig.cols[i][k];
        }
    }
    let rimc = match m {
        Mat::Body { rim, .. } | Mat::Head { rim, .. } => *rim,
    };
    let rim = pow(1.0 - n[2].clamp(0.0, 1.0), rimc[3].max(0.0));
    let mut c = [0, 1, 2].map(|k| alb[k] * (l[k] + rig.ambient[k]) + rim * rimc[k]);
    let mut env_b = 0.0;
    if let Mat::Body {
        reflect: Some(r),
        env: Some(e),
        ..
    } = m
    {
        let s = e.sample(0.5 + 0.5 * n[0], 0.5 - 0.5 * n[1]);
        for k in 0..3 {
            c[k] += s[k] * r;
        }
        env_b = s[2] * r;
    }
    let a = match m {
        Mat::Body { transparency: Some(tr), .. } => ((1.0 - tr) * alb[3] + l[2] + rimc[2] * rim + env_b).clamp(0.0, 1.0),
        _ => 1.0,
    };
    (c, a)
}

/// Bounds (min, max) of the parts' vertices.
pub fn bounds(parts: &[Part]) -> ([f32; 3], [f32; 3]) {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in parts {
        for v in &p.verts {
            for k in 0..3 {
                lo[k] = lo[k].min(v.pos[k]);
                hi[k] = hi[k].max(v.pos[k]);
            }
        }
    }
    (lo, hi)
}

/// An orthographic camera turned by `yaw` degrees about the vertical axis through `look`: `look` lands on
/// pixel (`at_x`, `at_y`) of a `w` x `h` image, `ppm` pixels per metre.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub yaw: f32,
    pub look: [f32; 3],
    pub ppm: f32,
    pub at_x: f32,
    pub at_y: f32,
    pub w: usize,
    pub h: usize,
}

/// Screen position (x, y, depth) and view-space normal of every vertex of every part.
fn project(parts: &[Part], v: &View) -> Vec<Vec<([f32; 3], [f32; 3])>> {
    let (s, c) = v.yaw.to_radians().sin_cos();
    let rot = |p: [f32; 3]| [p[0] * c + p[2] * s, p[1], -p[0] * s + p[2] * c];
    let [cx, cy, cz] = v.look;
    parts
        .iter()
        .map(|p| {
            p.verts
                .iter()
                .map(|vt| {
                    let q = rot([vt.pos[0] - cx, vt.pos[1] - cy, vt.pos[2] - cz]);
                    ([v.at_x + q[0] * v.ppm, v.at_y - q[1] * v.ppm, q[2]], rot(vt.nrm))
                })
                .collect()
        })
        .collect()
}

/// One triangle of a part, set up to be drawn into rows `y0..y1` of a view `w` wide: its screen points, the area they span, the box of
/// samples it can reach, and what its corners give the shader (their vertices and view-space normals).
struct Tri<'a> {
    pts: [[f32; 3]; 3],
    area: f32,
    boxed: (usize, usize, usize, usize),
    nuv: usize,
    verts: [&'a Vert; 3],
    nrm: [[f32; 3]; 3],
}

impl<'a> Tri<'a> {
    /// None for a triangle with a corner that is not a vertex, one with no area and one that reaches no sample of the rows.
    fn new(p: &'a Part, tv: &[([f32; 3], [f32; 3])], t: &[u32; 3], w: usize, y0: usize, y1: usize) -> Option<Tri<'a>> {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        if a >= tv.len() || b >= tv.len() || c >= tv.len() {
            return None;
        }
        let pts = [tv[a].0, tv[b].0, tv[c].0];
        let area = (pts[1][0] - pts[0][0]) * (pts[2][1] - pts[0][1]) - (pts[2][0] - pts[0][0]) * (pts[1][1] - pts[0][1]);
        if area.abs() < 1e-9 {
            return None;
        }
        let fminx = floor(pts.iter().map(|q| q[0]).fold(f32::MAX, f32::min)).max(0.0);
        let fmaxx = ceil(pts.iter().map(|q| q[0]).fold(f32::MIN, f32::max)).min(w as f32 - 1.0);
        let fminy = floor(pts.iter().map(|q| q[1]).fold(f32::MAX, f32::min)).max(y0 as f32);
        let fmaxy = ceil(pts.iter().map(|q| q[1]).fold(f32::MIN, f32::max)).min(y1 as f32 - 1.0);
        if fminx > fmaxx || fminy > fmaxy {
            return None;
        }
        let verts = [&p.verts[a], &p.verts[b], &p.verts[c]];
        Some(Tri {
            pts,
            area,
            boxed: (fminx as usize, fmaxx as usize, fminy as usize, fmaxy as usize),
            nuv: verts[0].uv.len().min(verts[1].uv.len()).min(verts[2].uv.len()).min(6),
            verts,
            nrm: [tv[a].1, tv[b].1, tv[c].1],
        })
    }

    /// The weights of the corners at the sample (fx, fy), when it is inside the triangle.
    #[inline]
    fn weights(&self, fx: f32, fy: f32) -> Option<[f32; 3]> {
        let pts = &self.pts;
        let l0 = ((pts[1][0] - fx) * (pts[2][1] - fy) - (pts[2][0] - fx) * (pts[1][1] - fy)) / self.area;
        let l1 = ((pts[2][0] - fx) * (pts[0][1] - fy) - (pts[0][0] - fx) * (pts[2][1] - fy)) / self.area;
        let l2 = 1.0 - l0 - l1;
        if l0 < 0.0 || l1 < 0.0 || l2 < 0.0 {
            return None;
        }
        Some([l0, l1, l2])
    }

    #[inline]
    fn depth(&self, l: &[f32; 3]) -> f32 {
        l[0] * self.pts[0][2] + l[1] * self.pts[1][2] + l[2] * self.pts[2][2]
    }

    /// The lit colour and alpha of the surface at weights `l`.
    #[inline]
    fn shade(&self, mat: &Mat, rig: &Rig, l: &[f32; 3]) -> ([f32; 3], f32) {
        let [l0, l1, l2] = *l;
        let [va, vb, vc] = self.verts;
        let mut uv = [[0f32; 2]; 6];
        for k in 0..self.nuv {
            uv[k] = [0, 1].map(|j| l0 * va.uv[k][j] + l1 * vb.uv[k][j] + l2 * vc.uv[k][j]);
        }
        let col = [0, 1, 2].map(|j| l0 * va.col[j] + l1 * vb.col[j] + l2 * vc.col[j]);
        let valpha = l0 * va.alpha + l1 * vb.alpha + l2 * vc.alpha;
        let alb = albedo(mat, &uv[..self.nuv], col, valpha);
        let n = norm([0, 1, 2].map(|j| l0 * self.nrm[0][j] + l1 * self.nrm[1][j] + l2 * self.nrm[2][j]));
        light(rig, mat, alb, n)
    }
}

/// What the opaque parts leave at a sample that nothing has been drawn at: no triangle.
const NO_TRI: u64 = u64::MAX;

/// A triangle of the parts: its part, and its place among that part's triangles.
type TriRef = (u32, u32);

/// Rasterizes rows `y0..y1` of the view into `img` (whose first row is row `y0`; `stride` pixels per row, the
/// view starting at column `x0`) and `zb` (the same rows, `v.w` per row). Opaque parts first, then the
/// transparent ones blended over them.
#[allow(clippy::too_many_arguments)]
fn raster(
    parts: &[Part],
    tv: &[Vec<([f32; 3], [f32; 3])>],
    v: &View,
    rig: &Rig,
    img: &mut [u8],
    zb: &mut [f32],
    stride: usize,
    x0: usize,
    y0: usize,
    y1: usize,
) {
    let all: Vec<TriRef> = parts
        .iter()
        .enumerate()
        .flat_map(|(pi, p)| (0..p.tris.len() as u32).map(move |ti| (pi as u32, ti)))
        .collect();
    let mut nearest = vec![NO_TRI; (y1 - y0) * v.w];
    raster_tris(parts, tv, &all, v, rig, img, zb, &mut nearest, stride, x0, y0, y1);
}

/// `raster` for the triangles `tris` (in the order the parts and their triangles come in) and with the buffer `nearest` (the rows' samples,
/// each `NO_TRI`), which a caller that draws many bands keeps from one to the next.
///
/// The opaque parts are drawn in two goes: the depth test over every triangle in turn, which leaves the triangle that is nearest at each
/// sample, and then each sample shaded once, from that one. Shading every triangle that passes the test as it comes (and again for each
/// that covers it later) gives the same picture, the same colour in the same samples, for the cost of every layer of a figure drawn over
/// another (the body under its clothes, a head under its hair).
#[allow(clippy::too_many_arguments)]
fn raster_tris(
    parts: &[Part],
    tv: &[Vec<([f32; 3], [f32; 3])>],
    tris: &[TriRef],
    v: &View,
    rig: &Rig,
    img: &mut [u8],
    zb: &mut [f32],
    nearest: &mut [u64],
    stride: usize,
    x0: usize,
    y0: usize,
    y1: usize,
) {
    let w1 = v.w;
    for &(pi, ti) in tris {
        let (p, tv) = (&parts[pi as usize], &tv[pi as usize]);
        if p.mat.transparent() {
            continue;
        }
        let Some(tri) = Tri::new(p, tv, &p.tris[ti as usize], w1, y0, y1) else {
            continue;
        };
        let (minx, maxx, miny, maxy) = tri.boxed;
        for y in miny..=maxy {
            for x in minx..=maxx {
                let Some(l) = tri.weights(x as f32 + 0.5, y as f32 + 0.5) else {
                    continue;
                };
                let z = tri.depth(&l);
                let zi = (y - y0) * w1 + x;
                if z <= zb[zi] {
                    continue;
                }
                zb[zi] = z;
                nearest[zi] = ((pi as u64) << 32) | ti as u64;
            }
        }
    }
    // each sample shaded once; the neighbours of a triangle's sample mostly have the same one, which is set up only when it changes
    let mut at: Option<(u64, Tri)> = None;
    for y in y0..y1 {
        for x in 0..w1 {
            let id = nearest[(y - y0) * w1 + x];
            if id == NO_TRI {
                continue;
            }
            if at.as_ref().is_none_or(|(held, _)| *held != id) {
                let (pi, ti) = ((id >> 32) as usize, (id & 0xffff_ffff) as usize);
                at = Tri::new(&parts[pi], &tv[pi], &parts[pi].tris[ti], w1, y0, y1).map(|t| (id, t));
            }
            let Some((_, tri)) = &at else { continue };
            let Some(l) = tri.weights(x as f32 + 0.5, y as f32 + 0.5) else {
                continue;
            };
            let (c, _) = tri.shade(&parts[(id >> 32) as usize].mat, rig, &l);
            let o = ((y - y0) * stride + x0 + x) * 4;
            for k in 0..3 {
                img[o + k] = (c[k] * 255.0).clamp(0.0, 255.0) as u8;
            }
            img[o + 3] = 255;
        }
    }
    // the transparent parts, in order, blended over what is there without hiding what is behind
    for &(pi, ti) in tris {
        let (p, tv) = (&parts[pi as usize], &tv[pi as usize]);
        if !p.mat.transparent() {
            continue;
        }
        let Some(tri) = Tri::new(p, tv, &p.tris[ti as usize], w1, y0, y1) else {
            continue;
        };
        let (minx, maxx, miny, maxy) = tri.boxed;
        for y in miny..=maxy {
            for x in minx..=maxx {
                let Some(l) = tri.weights(x as f32 + 0.5, y as f32 + 0.5) else {
                    continue;
                };
                let z = tri.depth(&l);
                if z <= zb[(y - y0) * w1 + x] {
                    continue;
                }
                let (c, a) = tri.shade(&p.mat, rig, &l);
                let o = ((y - y0) * stride + x0 + x) * 4;
                let da = img[o + 3] as f32 / 255.0;
                let oa = a + da * (1.0 - a);
                for k in 0..3 {
                    let src = (c[k] * 255.0).clamp(0.0, 255.0);
                    let dst = img[o + k] as f32;
                    img[o + k] = if oa > 0.0 {
                        ((src * a + dst * da * (1.0 - a)) / oa).clamp(0.0, 255.0) as u8
                    } else {
                        0
                    };
                }
                img[o + 3] = (oa * 255.0) as u8;
            }
        }
    }
}

/// Draws the parts into `img` (RGBA, `stride` pixels per row, the view starting at column `x0`), keeping the
/// nearest surface per pixel in `zb`, in horizontal bands across the CPU's cores.
fn draw(parts: &[Part], v: &View, img: &mut [u8], stride: usize, x0: usize, zb: &mut [f32], threads: usize) {
    let rig = Rig::default();
    let tv = project(parts, v);
    let threads = threads.clamp(1, 16);
    let rows = v.h.div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (k, (ib, zbb)) in img.chunks_mut(rows * stride * 4).zip(zb.chunks_mut(rows * v.w)).enumerate() {
            let (tv, rig) = (&tv, &rig);
            let y0 = k * rows;
            let y1 = (y0 + rows).min(v.h);
            s.spawn(move || raster(parts, tv, v, rig, ib, zbb, stride, x0, y0, y1));
        }
    });
}

/// One view on a transparent background (RGBA, alpha 0 where nothing is drawn). With `ss` > 1 the view is
/// drawn that many times larger and box-filtered down, for smooth edges.
pub fn render_view(parts: &[Part], v: &View, ss: usize) -> Vec<u8> {
    render_view_on(parts, v, ss, std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4))
}

/// `render_view` on at most `threads` threads.
pub fn render_view_on(parts: &[Part], v: &View, ss: usize, threads: usize) -> Vec<u8> {
    let ss = ss.max(1);
    let big = View {
        ppm: v.ppm * ss as f32,
        at_x: v.at_x * ss as f32,
        at_y: v.at_y * ss as f32,
        w: v.w * ss,
        h: v.h * ss,
        ..*v
    };
    let mut img = vec![0u8; big.w * big.h * 4];
    let mut zb = vec![f32::MIN; big.w * big.h];
    draw(parts, &big, &mut img, big.w, 0, &mut zb, threads);
    if ss == 1 {
        return img;
    }
    // Box filter with premultiplied colour, so the transparent background does not darken the edges.
    let mut out = vec![0u8; v.w * v.h * 4];
    let n = (ss * ss) as u32;
    for y in 0..v.h {
        for x in 0..v.w {
            let mut acc = [0u32; 4];
            for sy in 0..ss {
                for sx in 0..ss {
                    let o = ((y * ss + sy) * big.w + x * ss + sx) * 4;
                    let a = img[o + 3] as u32;
                    for k in 0..3 {
                        acc[k] += img[o + k] as u32 * a / 255;
                    }
                    acc[3] += a;
                }
            }
            let o = (y * v.w + x) * 4;
            out[o + 3] = (acc[3] / n) as u8;
            for k in 0..3 {
                if let Some(c) = (acc[k] * 255).checked_div(acc[3]) {
                    out[o + k] = c.min(255) as u8;
                }
            }
        }
    }
    out
}

/// Renders the parts from the given yaw angles side by side; returns RGBA (width = h * views).
pub fn render(parts: &[Part], views: &[f32], h: usize) -> (usize, usize, Vec<u8>) {
    let (lo, hi) = bounds(parts);
    // AVDUMP_SPAN fixes the framing (metres across the view) so renders can be compared; the view then sits
    // on y = 0 instead of the bounds centre.
    let fixed: Option<f32> = std::env::var("AVDUMP_SPAN").ok().and_then(|v| v.parse().ok());
    let span = fixed.unwrap_or((hi[1] - lo[1]).max(hi[0] - lo[0]).max(hi[2] - lo[2]).max(1e-6) * 1.08);
    let look = [
        (lo[0] + hi[0]) / 2.0,
        if fixed.is_some() { span * 0.46 } else { (lo[1] + hi[1]) / 2.0 },
        (lo[2] + hi[2]) / 2.0,
    ];
    let mut out = Vec::new();
    for &yaw in views {
        let v = View {
            yaw,
            look,
            ppm: h as f32 / span,
            at_x: h as f32 / 2.0,
            at_y: h as f32 / 2.0,
            w: h,
            h,
        };
        out.push(render_view(parts, &v, 2));
    }
    // Side by side over the old dark blue backdrop.
    let w = h * views.len();
    let mut img = vec![0u8; w * h * 4];
    for (vi, one) in out.iter().enumerate() {
        for y in 0..h {
            for x in 0..h {
                let s = (y * h + x) * 4;
                let d = (y * w + vi * h + x) * 4;
                let a = one[s + 3] as u32;
                for (k, bg) in [52u32, 56, 82].iter().enumerate() {
                    img[d + k] = ((one[s + k] as u32 * a + bg * (255 - a)) / 255) as u8;
                }
                img[d + 3] = 255;
            }
        }
    }
    (w, h, img)
}

/// What the rasterizer, the texture sampler and the camera's render did before the opaque parts were shaded once a sample, the bytes were
/// looked up rather than divided and the bands were filtered where they are drawn: the pictures they make are the same, which the tests
/// below hold them to (and `live_bench --check` on a real figure, with the `reference` feature).
#[cfg(any(test, feature = "reference"))]
pub mod reference {
    use super::*;

    pub use super::camera::render_camera_region_as_it_was as render_camera_region;

    /// `Tex::sample` as it was: each byte divided by 255 where it is read.
    pub fn sample(t: &Tex, u: f32, v: f32) -> [f32; 4] {
        let x = u * t.w as f32 - 0.5;
        let y = v * t.h as f32 - 0.5;
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let at = |xi: i64, yi: i64| {
            if t.border && (xi < 0 || yi < 0 || xi >= t.w as i64 || yi >= t.h as i64) {
                return [0.0; 4];
            }
            let xi = xi.rem_euclid(t.w as i64) as usize;
            let yi = yi.rem_euclid(t.h as i64) as usize;
            let o = (yi * t.w + xi) * 4;
            [0, 1, 2, 3].map(|k| t.rgba[o + k] as f32 / 255.0)
        };
        let (a, b, c, d) = (
            at(x0 as i64, y0 as i64),
            at(x0 as i64 + 1, y0 as i64),
            at(x0 as i64, y0 as i64 + 1),
            at(x0 as i64 + 1, y0 as i64 + 1),
        );
        [0, 1, 2, 3].map(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy)
    }

    /// `raster` as it was: every triangle shaded in every sample it passes the depth test in, in turn.
    #[allow(clippy::too_many_arguments)]
    pub fn raster_in_turn(
        parts: &[Part],
        tv: &[Vec<([f32; 3], [f32; 3])>],
        v: &View,
        rig: &Rig,
        img: &mut [u8],
        zb: &mut [f32],
        stride: usize,
        x0: usize,
        y0: usize,
        y1: usize,
    ) {
        let w1 = v.w;
        for pass in 0..2 {
            for (p, tv) in parts.iter().zip(tv) {
                if p.mat.transparent() != (pass == 1) {
                    continue;
                }
                for t in &p.tris {
                    let (a, b, cc) = (t[0] as usize, t[1] as usize, t[2] as usize);
                    if a >= tv.len() || b >= tv.len() || cc >= tv.len() {
                        continue;
                    }
                    let pts = [tv[a].0, tv[b].0, tv[cc].0];
                    let area = (pts[1][0] - pts[0][0]) * (pts[2][1] - pts[0][1]) - (pts[2][0] - pts[0][0]) * (pts[1][1] - pts[0][1]);
                    if area.abs() < 1e-9 {
                        continue;
                    }
                    let fminx = pts.iter().map(|q| q[0]).fold(f32::MAX, f32::min).floor().max(0.0);
                    let fmaxx = pts.iter().map(|q| q[0]).fold(f32::MIN, f32::max).ceil().min(w1 as f32 - 1.0);
                    let fminy = pts.iter().map(|q| q[1]).fold(f32::MAX, f32::min).floor().max(y0 as f32);
                    let fmaxy = pts.iter().map(|q| q[1]).fold(f32::MIN, f32::max).ceil().min(y1 as f32 - 1.0);
                    if fminx > fmaxx || fminy > fmaxy {
                        continue;
                    }
                    let (minx, maxx, miny, maxy) = (fminx as usize, fmaxx as usize, fminy as usize, fmaxy as usize);
                    let (va, vb, vc) = (&p.verts[a], &p.verts[b], &p.verts[cc]);
                    let nuv = va.uv.len().min(vb.uv.len()).min(vc.uv.len()).min(6);
                    for y in miny..=maxy {
                        for x in minx..=maxx {
                            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                            let l0 = ((pts[1][0] - fx) * (pts[2][1] - fy) - (pts[2][0] - fx) * (pts[1][1] - fy)) / area;
                            let l1 = ((pts[2][0] - fx) * (pts[0][1] - fy) - (pts[0][0] - fx) * (pts[2][1] - fy)) / area;
                            let l2 = 1.0 - l0 - l1;
                            if l0 < 0.0 || l1 < 0.0 || l2 < 0.0 {
                                continue;
                            }
                            let z = l0 * pts[0][2] + l1 * pts[1][2] + l2 * pts[2][2];
                            let zi = (y - y0) * w1 + x;
                            if z <= zb[zi] {
                                continue;
                            }
                            let mut uv = [[0f32; 2]; 6];
                            for k in 0..nuv {
                                uv[k] = [0, 1].map(|j| l0 * va.uv[k][j] + l1 * vb.uv[k][j] + l2 * vc.uv[k][j]);
                            }
                            let col = [0, 1, 2].map(|j| l0 * va.col[j] + l1 * vb.col[j] + l2 * vc.col[j]);
                            let valpha = l0 * va.alpha + l1 * vb.alpha + l2 * vc.alpha;
                            let alb = albedo(&p.mat, &uv[..nuv], col, valpha);
                            let n = norm([0, 1, 2].map(|j| l0 * tv[a].1[j] + l1 * tv[b].1[j] + l2 * tv[cc].1[j]));
                            let (c, lit_a) = light(rig, &p.mat, alb, n);
                            let o = ((y - y0) * stride + x0 + x) * 4;
                            if pass == 0 {
                                zb[zi] = z;
                                for k in 0..3 {
                                    img[o + k] = (c[k] * 255.0).clamp(0.0, 255.0) as u8;
                                }
                                img[o + 3] = 255;
                            } else {
                                let a = lit_a;
                                let da = img[o + 3] as f32 / 255.0;
                                let oa = a + da * (1.0 - a);
                                for k in 0..3 {
                                    let src = (c[k] * 255.0).clamp(0.0, 255.0);
                                    let dst = img[o + k] as f32;
                                    img[o + k] = if oa > 0.0 {
                                        ((src * a + dst * da * (1.0 - a)) / oa).clamp(0.0, 255.0) as u8
                                    } else {
                                        0
                                    };
                                }
                                img[o + 3] = (oa * 255.0) as u8;
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small deterministic generator: the tests draw made-up figures, the same ones every run.
    pub(crate) struct Lcg(pub u64);

    impl Lcg {
        pub fn next(&mut self) -> u32 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) as u32
        }
        /// 0 to 1.
        pub fn unit(&mut self) -> f32 {
            self.next() as f32 / (1u32 << 31) as f32
        }
        pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
            lo + (hi - lo) * self.unit()
        }
    }

    pub(crate) fn texture(r: &mut Lcg, w: usize, h: usize, border: bool) -> Tex {
        Tex {
            w,
            h,
            rgba: Arc::new((0..w * h * 4).map(|_| r.next() as u8).collect()),
            border,
            layers: 1,
        }
    }

    /// A figure of made-up parts layered in front of each other in the order they are drawn: opaque body parts with all three of the
    /// body shaders' textures (and one shiny with a sphere map), a head, and a transparent part over them.
    pub(crate) fn figure(r: &mut Lcg, w: usize, h: usize) -> Vec<Part> {
        let mut parts = Vec::new();
        for k in 0..5 {
            let tex = |r: &mut Lcg, border| Some(texture(r, 8 + k, 16 - k, border));
            let mat = match k {
                0 | 1 => Mat::Body {
                    colour: tex(r, false),
                    intensity: tex(r, false),
                    decal: tex(r, true),
                    cc: [[0.9, 0.2, 0.1], [0.1, 0.8, 0.3], [0.2, 0.3, 0.9]],
                    reflect: None,
                    transparency: None,
                    env: None,
                    rim: [0.2, 0.3, 0.4, 2.5],
                },
                2 => Mat::Body {
                    colour: tex(r, false),
                    intensity: tex(r, false),
                    decal: None,
                    cc: [[0.5; 3]; 3],
                    reflect: Some(0.4),
                    transparency: None,
                    env: tex(r, false),
                    rim: [0.1, 0.1, 0.3, 3.0],
                },
                3 => Mat::Head {
                    tex: [tex(r, true), tex(r, true), tex(r, true), tex(r, true), tex(r, true), tex(r, true)],
                    tones: [[0.8, 0.6, 0.5]; 9],
                    side: 0,
                    rim: [0.3, 0.2, 0.2, 2.0],
                },
                _ => Mat::Body {
                    colour: tex(r, false),
                    intensity: None,
                    decal: None,
                    cc: [[1.0; 3]; 3],
                    reflect: None,
                    transparency: Some(0.35),
                    env: None,
                    rim: [0.2, 0.2, 0.2, 1.5],
                },
            };
            let n_verts = 60;
            let verts: Vec<Vert> = (0..n_verts)
                .map(|_| Vert {
                    pos: [0.0; 3],
                    nrm: [r.range(-1.0, 1.0), r.range(-1.0, 1.0), r.range(0.1, 1.0)],
                    uv: (0..if k == 3 { 6 } else { 3 })
                        .map(|_| [r.range(-0.3, 1.3), r.range(-0.3, 1.3)])
                        .collect(),
                    col: [r.range(0.5, 1.0), r.range(0.5, 1.0), r.range(0.5, 1.0)],
                    alpha: r.range(0.5, 1.0),
                    skin: [(0, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)],
                })
                .collect();
            // screen positions in the same pixels as the view, with depth: the parts overlap and cross
            let tris: Vec<[u32; 3]> = (0..30)
                .map(|_| [r.next() % n_verts as u32, r.next() % n_verts as u32, r.next() % n_verts as u32])
                .collect();
            let mut part = Part { verts, tris, mat, mask: 0 };
            for v in &mut part.verts {
                v.pos = [r.range(0.0, w as f32), r.range(0.0, h as f32), r.range(-1.0, 1.0)];
            }
            parts.push(part);
        }
        parts
    }

    /// The projected vertices a rasterizer is given: the part's own positions as screen points, its normals as they are.
    pub(crate) fn projected(parts: &[Part]) -> Vec<Vec<([f32; 3], [f32; 3])>> {
        parts.iter().map(|p| p.verts.iter().map(|v| (v.pos, v.nrm)).collect()).collect()
    }

    #[test]
    fn a_texture_is_sampled_as_it_was_with_its_bytes_looked_up() {
        let mut r = Lcg(7);
        for border in [false, true] {
            let t = texture(&mut r, 13, 9, border);
            for _ in 0..4000 {
                // inside, outside and far outside (wrapping or the transparent border)
                let (u, v) = (r.range(-2.5, 3.5), r.range(-2.5, 3.5));
                assert_eq!(t.sample(u, v), reference::sample(&t, u, v), "({u}, {v}), border {border}");
            }
            // on the texture's edges, where the four texels are not all in it, and on its texels' centres
            for k in 0..13 * 9 * 4 {
                let (u, v) = ((k % 13) as f32 / 13.0 + 0.5 / 13.0, (k / 13 % 9) as f32 / 9.0 + 0.5 / 9.0);
                let (du, dv) = ((k / 117 % 2) as f32 * 1e-6, (k / 234 % 2) as f32 * 1e-6);
                assert_eq!(
                    t.sample(u + du, v + dv),
                    reference::sample(&t, u + du, v + dv),
                    "({u}, {v}), border {border}"
                );
            }
        }
    }

    /// `floor` and `ceil` are the library's, bit for bit: negative numbers and zeros, whole numbers, the edges of what an i32 holds,
    /// the very large, the infinities and NaN.
    #[test]
    fn floor_and_ceil_are_the_libraries() {
        let mut r = Lcg(11);
        let mut xs = vec![
            0.0f32,
            -0.0,
            0.5,
            -0.5,
            1.0,
            -1.0,
            1.5,
            -1.5,
            0.999_999_94,
            -0.999_999_94,
            8_388_607.5,
            -8_388_607.5,
            8_388_608.0,
            2_147_483_520.0,
            -2_147_483_520.0,
            2_147_483_648.0,
            -2_147_483_648.0,
            3.4e38,
            -3.4e38,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NAN,
            f32::MIN_POSITIVE,
            -f32::MIN_POSITIVE,
            1e-40,
            -1e-40,
        ];
        xs.extend((0..20_000).map(|_| r.range(-3000.0, 3000.0)));
        xs.extend((0..2_000).map(|_| r.range(-1.0, 1.0)));
        for x in xs {
            let (f, c) = (floor(x), ceil(x));
            assert!(
                f.to_bits() == x.floor().to_bits() || (f.is_nan() && x.floor().is_nan()),
                "floor({x}) = {f}, the library's {}",
                x.floor()
            );
            assert!(
                c.to_bits() == x.ceil().to_bits() || (c.is_nan() && x.ceil().is_nan()),
                "ceil({x}) = {c}, the library's {}",
                x.ceil()
            );
        }
    }

    /// `pow` stays within two units of the last place of the library's, and is exact where the answer is exact: nothing to the power 0,
    /// the number itself to the power 1.
    #[test]
    fn the_rim_power_is_the_librarys_to_within_the_last_place() {
        let ulps = |a: f32, b: f32| (a.to_bits() as i64 - b.to_bits() as i64).abs();
        let mut r = Lcg(13);
        let (mut worst, mut differ, mut n) = (0, 0u32, 0u32);
        for y in [0.0f32, 0.25, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 4.0, 5.5, 8.0, 16.0, 32.0, 64.0] {
            let xs = (0..3000)
                .map(|_| r.unit())
                .chain([1.0, 0.5, 0.999_999_9, 1e-6, 1e-20, 1e-30, 0.0, f32::MIN_POSITIVE]);
            for x in xs {
                let (a, b) = (pow(x, y), x.powf(y));
                worst = worst.max(ulps(a, b));
                differ += u32::from(a != b);
                n += 1;
                if y == 0.0 {
                    assert_eq!(a, 1.0, "pow({x}, 0)");
                }
                if y == 1.0 && x > 1e-30 {
                    assert_eq!(a, x, "pow({x}, 1)");
                }
            }
        }
        assert!(worst <= 2, "{worst} units of the last place from the library's");
        assert!(differ < n / 4, "{differ} of {n} powers are not the library's");
        // outside what it is for, it is the library's
        for (x, y) in [(2.0f32, 3.0f32), (0.5, -1.0), (0.5, 100.0), (f32::NAN, 2.0), (0.5, f32::NAN), (-0.5, 3.0)] {
            assert_eq!(pow(x, y).to_bits(), x.powf(y).to_bits(), "pow({x}, {y})");
        }
    }

    #[test]
    fn each_sample_shaded_once_from_the_nearest_triangle_is_the_picture_every_triangle_in_turn_makes() {
        let (w, h) = (48usize, 40usize);
        let view = View {
            yaw: 0.0,
            look: [0.0; 3],
            ppm: 1.0,
            at_x: 0.0,
            at_y: 0.0,
            w,
            h,
        };
        let rig = Rig::default();
        for seed in 1..=3u64 {
            let parts = figure(&mut Lcg(seed), w, h);
            let tv = projected(&parts);
            // the whole view in one band, and in bands with a first column that is not 0 and rows that do not start at 0
            for (x0, y0, y1, stride) in [(0, 0, h, w), (0, 7, 29, w), (5, 0, h, w + 9)] {
                let rows = y1 - y0;
                let (mut a, mut b) = (vec![0u8; rows * stride * 4], vec![0u8; rows * stride * 4]);
                let (mut za, mut zb) = (vec![f32::MIN; rows * w], vec![f32::MIN; rows * w]);
                raster(&parts, &tv, &view, &rig, &mut a, &mut za, stride, x0, y0, y1);
                reference::raster_in_turn(&parts, &tv, &view, &rig, &mut b, &mut zb, stride, x0, y0, y1);
                assert!(a == b, "seed {seed}, rows {y0}..{y1}: the pictures differ");
                assert!(
                    za.iter().zip(&zb).all(|(p, q)| p.to_bits() == q.to_bits()),
                    "seed {seed}: the depths differ"
                );
                let drawn = a.chunks(4).filter(|p| p[3] > 0).count();
                assert!(
                    drawn > rows * w / 8,
                    "seed {seed}: the figure should cover a good part of the view ({drawn})"
                );
            }
        }
    }

    /// A layer with no alpha anywhere blends nothing in: leaving it out, and the texture coordinates only it read, makes the same picture.
    #[test]
    fn a_layer_with_no_alpha_is_left_out_and_the_picture_is_the_same() {
        let (w, h) = (48usize, 40usize);
        let view = View {
            yaw: 0.0,
            look: [0.0; 3],
            ppm: 1.0,
            at_x: 0.0,
            at_y: 0.0,
            w,
            h,
        };
        let rig = Rig::default();
        let blank = |t: &mut Option<Tex>| {
            if let Some(t) = t {
                let mut px = (*t.rgba).clone();
                px.as_chunks_mut::<4>().0.iter_mut().for_each(|q| q[3] = 0);
                t.rgba = Arc::new(px);
            }
        };
        for seed in 1..=3u64 {
            let mut parts = figure(&mut Lcg(seed), w, h);
            for (k, p) in parts.iter_mut().enumerate() {
                match &mut p.mat {
                    // two garments with no custom colour and no decal
                    Mat::Body { intensity, decal, .. } if k < 2 => {
                        blank(intensity);
                        blank(decal);
                    }
                    // a head with no eyebrows and no mouth
                    Mat::Head { tex, .. } => {
                        blank(&mut tex[2]);
                        blank(&mut tex[4]);
                    }
                    _ => {}
                }
            }
            let kept = without_empty_layers(&parts);
            for k in 0..2 {
                assert!(
                    matches!(
                        &kept[k].mat,
                        Mat::Body {
                            colour: Some(_),
                            intensity: None,
                            decal: None,
                            ..
                        }
                    ),
                    "seed {seed}: garment {k}'s empty layers are left out"
                );
                assert!(kept[k].verts.iter().all(|v| v.uv.len() == 1), "only the colour's coordinates are read");
            }
            assert!(
                matches!(&kept[3].mat, Mat::Head { tex, .. } if tex[2].is_none() && tex[4].is_none() && tex[3].is_some() && tex[5].is_some()),
                "seed {seed}: the head's empty layers are left out, the others kept"
            );
            assert!(
                kept[3].verts.iter().all(|v| v.uv.len() == 6),
                "the face layers that are left read the last coordinate set"
            );
            // the shiny garment and the transparent one have layers that are not empty: as they were
            assert!(matches!(
                &kept[2].mat,
                Mat::Body {
                    intensity: Some(_),
                    env: Some(_),
                    ..
                }
            ));
            assert_eq!(kept[4].verts[0].uv.len(), 1, "a transparent part with only a colour reads one set");
            let tv = projected(&parts);
            let (mut a, mut b) = (vec![0u8; h * w * 4], vec![0u8; h * w * 4]);
            let (mut za, mut zb) = (vec![f32::MIN; h * w], vec![f32::MIN; h * w]);
            raster(&parts, &tv, &view, &rig, &mut a, &mut za, w, 0, 0, h);
            raster(&kept, &tv, &view, &rig, &mut b, &mut zb, w, 0, 0, h);
            assert!(a == b, "seed {seed}: the pictures differ");
            assert!(
                a.chunks(4).filter(|p| p[3] > 0).count() > h * w / 8,
                "seed {seed}: the figure is in the picture"
            );
        }
    }
}
