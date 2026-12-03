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

impl Tex {
    /// Bilinear, wrapping (or a transparent border); returns RGBA in 0..1.
    pub fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let x = u * self.w as f32 - 0.5;
        let y = v * self.h as f32 - 0.5;
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let at = |xi: i64, yi: i64| {
            if self.border && (xi < 0 || yi < 0 || xi >= self.w as i64 || yi >= self.h as i64) {
                return [0.0; 4];
            }
            let xi = xi.rem_euclid(self.w as i64) as usize;
            let yi = yi.rem_euclid(self.h as i64) as usize;
            let o = (yi * self.w + xi) * 4;
            [0, 1, 2, 3].map(|k| self.rgba[o + k] as f32 / 255.0)
        };
        let (a, b, c, d) = (
            at(x0 as i64, y0 as i64),
            at(x0 as i64 + 1, y0 as i64),
            at(x0 as i64, y0 as i64 + 1),
            at(x0 as i64 + 1, y0 as i64 + 1),
        );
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
    let rim = (1.0 - n[2].clamp(0.0, 1.0)).powf(rimc[3].max(0.0));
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
                            // Blended over what is there, without hiding what is behind.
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
