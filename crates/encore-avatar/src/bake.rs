//! UV-space bake of an avatar part's surface colour for engines that take one diffuse texture per material: every
//! triangle is rasterized in its first UV set, the other UV sets, the vertex colour and alpha are interpolated and
//! `shade::albedo` (the avatar shaders' colour math, before light) is evaluated per texel. The head's face layers
//! are sampled at slice 0, the neutral face (`Tex::sample` reads the first slice). Texels no triangle covers take
//! their nearest covered neighbour's colour (a few passes) so filtering at UV seams does not pull in the background.

use crate::shade::{albedo, Part};

pub struct Baked {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
    /// Texels written by two triangles with colours more than 8/255 apart (overlapping UVs that disagree).
    pub conflicts: usize,
    /// Vertices with a first UV outside 0..1 (wrapped).
    pub outside: usize,
}

pub fn bake(p: &Part, w: usize, h: usize) -> Baked {
    let mut rgba = vec![0u8; w * h * 4];
    let mut set = vec![false; w * h];
    let mut conflicts = 0;
    let outside = p
        .verts
        .iter()
        .filter(|v| v.uv.first().map_or(true, |u| u[0] < 0.0 || u[0] > 1.0 || u[1] < 0.0 || u[1] > 1.0))
        .count();
    for t in &p.tris {
        let v = [&p.verts[t[0] as usize], &p.verts[t[1] as usize], &p.verts[t[2] as usize]];
        if v.iter().any(|x| x.uv.is_empty()) {
            continue;
        }
        let s: Vec<[f32; 2]> = v.iter().map(|x| [x.uv[0][0] * w as f32, x.uv[0][1] * h as f32]).collect();
        let den = (s[1][1] - s[2][1]) * (s[0][0] - s[2][0]) + (s[2][0] - s[1][0]) * (s[0][1] - s[2][1]);
        if den.abs() < 1e-12 {
            continue;
        }
        let x0 = s.iter().map(|q| q[0]).fold(f32::MAX, f32::min).floor() as i64 - 1;
        let x1 = s.iter().map(|q| q[0]).fold(f32::MIN, f32::max).ceil() as i64 + 1;
        let y0 = s.iter().map(|q| q[1]).fold(f32::MAX, f32::min).floor() as i64 - 1;
        let y1 = s.iter().map(|q| q[1]).fold(f32::MIN, f32::max).ceil() as i64 + 1;
        let nuv = v.iter().map(|x| x.uv.len()).min().unwrap_or(0);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let l0 = ((s[1][1] - s[2][1]) * (px - s[2][0]) + (s[2][0] - s[1][0]) * (py - s[2][1])) / den;
                let l1 = ((s[2][1] - s[0][1]) * (px - s[2][0]) + (s[0][0] - s[2][0]) * (py - s[2][1])) / den;
                let l2 = 1.0 - l0 - l1;
                // A little outside the triangle too, so edges are covered without gaps.
                let e = -0.02;
                if l0 < e || l1 < e || l2 < e {
                    continue;
                }
                let l = [l0, l1, l2];
                let uv: Vec<[f32; 2]> = (0..nuv)
                    .map(|k| [0, 1].map(|c| (0..3).map(|j| l[j] * v[j].uv[k][c]).sum::<f32>()))
                    .collect();
                let col = [0, 1, 2].map(|c| (0..3).map(|j| l[j] * v[j].col[c]).sum::<f32>());
                let alpha = (0..3).map(|j| l[j] * v[j].alpha).sum::<f32>();
                let a = albedo(&p.mat, &uv, col, alpha);
                let (tx, ty) = (x.rem_euclid(w as i64) as usize, y.rem_euclid(h as i64) as usize);
                let i = ty * w + tx;
                let px8 = a.map(|c| (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
                let inside = l0 >= 0.0 && l1 >= 0.0 && l2 >= 0.0;
                if set[i] {
                    if inside && (0..4).any(|k| (rgba[4 * i + k] as i32 - px8[k] as i32).abs() > 8) {
                        conflicts += 1;
                    }
                    if !inside {
                        continue;
                    }
                }
                rgba[4 * i..4 * i + 4].copy_from_slice(&px8);
                set[i] = true;
            }
        }
    }
    // Dilate into uncovered texels.
    for _ in 0..8 {
        let prev = set.clone();
        let src = rgba.clone();
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if prev[i] {
                    continue;
                }
                for (dx, dy) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)] {
                    let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                    if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    if prev[j] {
                        rgba[4 * i..4 * i + 4].copy_from_slice(&src[4 * j..4 * j + 4]);
                        set[i] = true;
                        break;
                    }
                }
            }
        }
    }
    Baked {
        w,
        h,
        rgba,
        conflicts,
        outside,
    }
}
