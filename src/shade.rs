//! Textured software render of avatar parts, with the colour math of the avatar library's own pixel shaders
//! (AvatarEditor.xex, disassembled with `avdump shaders`):
//!
//!   shader_body_opaque_ps   tint   = I.r*CustomColor1 + I.g*CustomColor2 + I.b*CustomColor3   (I = s_intensityTex)
//!                           albedo = lerp(lerp(s_colourTex, tint, I.a), s_decalTex, decal.a) * vertex colour
//!   shader_head_opaque_ps   c = lerp(SkinTone, F.r*SkinFeature1Tone + F.g*SkinFeature2Tone + F.b*SkinTone, F.a)
//!                           then, each as lerp(c, T.r*Tone + T.g + T.b*SkinTone, T.a), in this order:
//!                           eye shadow (r*EyeShadowTone only), mouth, eyes (iris), facial hair, eyebrows;
//!                           albedo = c * vertex colour
//!   both then light: albedo * (ambient + 3 directional lights, the first shadowed) + rim.
//! The lights here are mine (the editor sets its own at run time): an ambient term, one key light, a rim.

#[derive(Clone)]
pub struct Tex {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
    /// Outside 0..1: clamp to transparent black (face layers) instead of wrapping.
    pub border: bool,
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
        let (a, b, c, d) = (at(x0 as i64, y0 as i64), at(x0 as i64 + 1, y0 as i64), at(x0 as i64, y0 as i64 + 1), at(x0 as i64 + 1, y0 as i64 + 1));
        [0, 1, 2, 3].map(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy)
    }
}

#[derive(Clone)]
pub struct Vert {
    pub pos: [f32; 3],
    pub nrm: [f32; 3],
    pub uv: Vec<[f32; 2]>,
    pub col: [f32; 3],
    /// Skin: up to four (bone, weight) pairs from the packed fields at +0x10 (weights) and +0x14 (bones).
    pub skin: [(u8, f32); 4],
}

pub enum Mat {
    Body { colour: Option<Tex>, intensity: Option<Tex>, decal: Option<Tex>, cc: [[f32; 3]; 3] },
    /// Textures by head sampler: 0 skin features, 1 facial hair, 2 eyebrows, 3 eyes, 4 mouth, 5 eye shadow.
    /// Tones: the manifest's nine colours in order (skin, hair, mouth, iris, eyebrows, eye shadow, facial hair,
    /// feature 1, feature 2).
    Head { tex: [Option<Tex>; 6], tones: [[f32; 3]; 9] },
}

pub struct Part {
    pub verts: Vec<Vert>,
    pub tris: Vec<[u32; 3]>,
    pub mat: Mat,
    pub mask: u32,
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn albedo(m: &Mat, uv: &[[f32; 2]], col: [f32; 3]) -> [f32; 3] {
    let tap = |t: &Option<Tex>, k: usize| -> [f32; 4] {
        match (t, uv.get(k)) {
            (Some(t), Some(c)) => t.sample(c[0], c[1]),
            _ => [0.0; 4],
        }
    };
    let c = match m {
        Mat::Body { colour, intensity, decal, cc } => {
            let base = match colour {
                Some(_) => {
                    let s = tap(colour, 0);
                    [s[0], s[1], s[2]]
                }
                None => [1.0; 3],
            };
            let i = tap(intensity, 1);
            let tint = [0, 1, 2].map(|k| i[0] * cc[0][k] + i[1] * cc[1][k] + i[2] * cc[2][k]);
            let c = lerp3(base, tint, i[3]);
            let d = tap(decal, 2);
            lerp3(c, [d[0], d[1], d[2]], d[3])
        }
        Mat::Head { tex, tones } => {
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
            c
        }
    };
    [c[0] * col[0], c[1] * col[1], c[2] * col[2]]
}

/// Renders the parts from the given yaw angles side by side; returns RGBA (width = h * views).
pub fn render(parts: &[Part], views: &[f32], h: usize) -> (usize, usize, Vec<u8>) {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in parts {
        for v in &p.verts {
            for k in 0..3 {
                lo[k] = lo[k].min(v.pos[k]);
                hi[k] = hi[k].max(v.pos[k]);
            }
        }
    }
    // AVDUMP_SPAN fixes the framing (metres across the view) so renders can be compared; the view then sits
    // on y = 0 instead of the bounds centre.
    let fixed: Option<f32> = std::env::var("AVDUMP_SPAN").ok().and_then(|v| v.parse().ok());
    let span = fixed.unwrap_or((hi[1] - lo[1]).max(hi[0] - lo[0]).max(hi[2] - lo[2]).max(1e-6) * 1.08);
    let (cx, cy, cz) = ((lo[0] + hi[0]) / 2.0, if fixed.is_some() { span * 0.46 } else { (lo[1] + hi[1]) / 2.0 }, (lo[2] + hi[2]) / 2.0);
    let w1 = h;
    let w = w1 * views.len();
    let mut img = vec![0u8; w * h * 4];
    for px in img.chunks_mut(4) {
        px.copy_from_slice(&[52, 56, 82, 255]);
    }
    let key = {
        let l = [-0.35f32, 0.55, 0.75];
        let n = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
        [l[0] / n, l[1] / n, l[2] / n]
    };
    for (vi, &yaw) in views.iter().enumerate() {
        let (s, c) = yaw.to_radians().sin_cos();
        let rot = |v: [f32; 3]| [v[0] * c + v[2] * s, v[1], -v[0] * s + v[2] * c];
        let mut zb = vec![f32::MIN; w1 * h];
        for p in parts {
            let tv: Vec<([f32; 3], [f32; 3])> = p
                .verts
                .iter()
                .map(|v| {
                    let q = rot([v.pos[0] - cx, v.pos[1] - cy, v.pos[2] - cz]);
                    ([(q[0] / span + 0.5) * w1 as f32, (0.5 - q[1] / span) * h as f32, q[2]], rot(v.nrm))
                })
                .collect();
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
                let minx = pts.iter().map(|v| v[0]).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
                let maxx = pts.iter().map(|v| v[0]).fold(f32::MIN, f32::max).ceil().min(w1 as f32 - 1.0) as usize;
                let miny = pts.iter().map(|v| v[1]).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
                let maxy = pts.iter().map(|v| v[1]).fold(f32::MIN, f32::max).ceil().min(h as f32 - 1.0) as usize;
                if minx > maxx || miny > maxy {
                    continue;
                }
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
                        let zi = y * w1 + x;
                        if z <= zb[zi] {
                            continue;
                        }
                        let (va, vb, vc) = (&p.verts[a], &p.verts[b], &p.verts[cc]);
                        let nuv = va.uv.len().min(vb.uv.len()).min(vc.uv.len());
                        let uv: Vec<[f32; 2]> = (0..nuv)
                            .map(|k| [0, 1].map(|j| l0 * va.uv[k][j] + l1 * vb.uv[k][j] + l2 * vc.uv[k][j]))
                            .collect();
                        let col = [0, 1, 2].map(|j| l0 * va.col[j] + l1 * vb.col[j] + l2 * vc.col[j]);
                        let alb = albedo(&p.mat, &uv, col);
                        let mut n = [0, 1, 2].map(|j| l0 * tv[a].1[j] + l1 * tv[b].1[j] + l2 * tv[cc].1[j]);
                        let nl = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
                        n = [n[0] / nl, n[1] / nl, n[2] / nl];
                        let ndl = (n[0] * key[0] + n[1] * key[1] + n[2] * key[2]).max(0.0);
                        let rim = (1.0 - n[2].abs().min(1.0)).powf(3.0) * 0.25;
                        let lit = 0.42 + 0.7 * ndl;
                        zb[zi] = z;
                        let o = (y * w + vi * w1 + x) * 4;
                        for k in 0..3 {
                            img[o + k] = ((alb[k] * lit + rim) * 255.0).clamp(0.0, 255.0) as u8;
                        }
                        img[o + 3] = 255;
                    }
                }
            }
        }
    }
    (w, h, img)
}
