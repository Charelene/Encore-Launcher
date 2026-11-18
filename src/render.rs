//! A small software rasterizer for checking decoded meshes: orthographic views, z-buffer, flat shading,
//! one colour per part. Writes a 24-bit BMP. Bind pose only (no skeleton, no skinning, no textures).

pub struct Part {
    pub tris: Vec<[[f32; 3]; 3]>,
    pub rgb: [f32; 3],
}

/// `views` are yaw angles in degrees; they are drawn side by side.
pub fn bmp(parts: &[Part], views: &[f32], h: usize) -> Vec<u8> {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in parts {
        for t in &p.tris {
            for v in t {
                for k in 0..3 {
                    lo[k] = lo[k].min(v[k]);
                    hi[k] = hi[k].max(v[k]);
                }
            }
        }
    }
    let span = (hi[1] - lo[1]).max(hi[0] - lo[0]).max(hi[2] - lo[2]).max(1e-6) * 1.08;
    let cx = (lo[0] + hi[0]) / 2.0;
    let cy = (lo[1] + hi[1]) / 2.0;
    let cz = (lo[2] + hi[2]) / 2.0;
    let w1 = h;
    let w = w1 * views.len();
    let mut img = vec![[38u8, 39, 64]; w * h];
    for (vi, &yaw) in views.iter().enumerate() {
        let (s, c) = yaw.to_radians().sin_cos();
        let mut zb = vec![f32::MIN; w1 * h];
        let light = {
            let l = [0.4f32, 0.6, 0.7];
            let n = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
            [l[0] / n, l[1] / n, l[2] / n]
        };
        for p in parts {
            for t in &p.tris {
                // Rotate about the vertical axis through the centre, then map to pixels.
                let q: Vec<[f32; 3]> = t
                    .iter()
                    .map(|v| {
                        let (x, z) = (v[0] - cx, v[2] - cz);
                        [x * c + z * s, v[1] - cy, -x * s + z * c]
                    })
                    .collect();
                let e1 = [q[1][0] - q[0][0], q[1][1] - q[0][1], q[1][2] - q[0][2]];
                let e2 = [q[2][0] - q[0][0], q[2][1] - q[0][1], q[2][2] - q[0][2]];
                let mut n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
                let nl = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                if nl < 1e-12 {
                    continue;
                }
                n = [n[0] / nl, n[1] / nl, n[2] / nl];
                let shade = 0.25 + 0.75 * (n[0] * light[0] + n[1] * light[1] + n[2] * light[2]).abs();
                let col = [
                    (p.rgb[0] * shade * 255.0).min(255.0) as u8,
                    (p.rgb[1] * shade * 255.0).min(255.0) as u8,
                    (p.rgb[2] * shade * 255.0).min(255.0) as u8,
                ];
                let px: Vec<[f32; 3]> = q
                    .iter()
                    .map(|v| [(v[0] / span + 0.5) * w1 as f32, (0.5 - v[1] / span) * h as f32, v[2]])
                    .collect();
                let minx = px.iter().map(|v| v[0]).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
                let maxx = px.iter().map(|v| v[0]).fold(f32::MIN, f32::max).ceil().min(w1 as f32 - 1.0) as usize;
                let miny = px.iter().map(|v| v[1]).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
                let maxy = px.iter().map(|v| v[1]).fold(f32::MIN, f32::max).ceil().min(h as f32 - 1.0) as usize;
                let area = (px[1][0] - px[0][0]) * (px[2][1] - px[0][1]) - (px[2][0] - px[0][0]) * (px[1][1] - px[0][1]);
                if area.abs() < 1e-9 {
                    continue;
                }
                for y in miny..=maxy {
                    for x in minx..=maxx {
                        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                        let w0 = ((px[1][0] - fx) * (px[2][1] - fy) - (px[2][0] - fx) * (px[1][1] - fy)) / area;
                        let w1b = ((px[2][0] - fx) * (px[0][1] - fy) - (px[0][0] - fx) * (px[2][1] - fy)) / area;
                        let w2 = 1.0 - w0 - w1b;
                        if w0 < 0.0 || w1b < 0.0 || w2 < 0.0 {
                            continue;
                        }
                        let z = w0 * px[0][2] + w1b * px[1][2] + w2 * px[2][2];
                        let i = y * w1 + x;
                        if z > zb[i] {
                            zb[i] = z;
                            img[y * w + vi * w1 + x] = col;
                        }
                    }
                }
            }
        }
    }
    // BMP, bottom-up rows, 24-bit.
    let row = (w * 3 + 3) & !3;
    let size = 54 + row * h;
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(h as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&[0u8; 24]);
    for y in (0..h).rev() {
        let start = out.len();
        for x in 0..w {
            let c = img[y * w + x];
            out.extend_from_slice(&[c[2], c[1], c[0]]);
        }
        while out.len() - start < row {
            out.push(0);
        }
    }
    out
}
