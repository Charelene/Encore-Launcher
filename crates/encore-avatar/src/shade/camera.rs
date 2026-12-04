//! A perspective camera for the avatar renderer, built as the dash builds the one its XuiAvatar control draws with.

use super::{ceil, floor, norm, raster_tris, Part, Rig, TriRef, View, NO_TRI};
use std::sync::Mutex;

/// A right-handed look-at camera with a vertical-FOV perspective filling a `w` x `h` image, the way the dash builds the one its
/// XuiAvatar control draws with (dash.xex 17559, FUN_9276d698: z = normalize(eye - focus), x = normalize(up x z), y = z x x; a
/// PerspectiveFovRH with near 0.01 and far 20). The avatar stands on y = 0 facing +z.
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub eye: [f32; 3],
    pub focus: [f32; 3],
    pub up: [f32; 3],
    /// Vertical field of view in degrees.
    pub fov_y: f32,
    pub w: usize,
    pub h: usize,
}

impl Camera {
    /// XuiAvatar with UseCustomView: the 45 degree look-at from the scene's eye, focus and up.
    pub fn custom(eye: [f32; 3], focus: [f32; 3], up: [f32; 3], w: usize, h: usize) -> Camera {
        Camera {
            eye,
            focus,
            up,
            fov_y: 45.0,
            w,
            h,
        }
    }

    /// XuiAvatar's default full-body view (RenderView 0) for a control of aspect `w / h`: the camera frames x -1.1..1.1, y -0.2..2.2,
    /// looking at (0, 1, 0) from z = 1.1 + 2.75 f with f = max(1.2, 1.1 / aspect), and a vertical FOV of 2 atan(1 / 2.75).
    pub fn default_view(w: usize, h: usize) -> Camera {
        let aspect = w as f32 / h as f32;
        let f = 1.2f32.max(1.1 / aspect);
        Camera {
            eye: [0.0, 1.0, 1.1 + 2.75 * f],
            focus: [0.0, 1.0, 0.0],
            up: [0.0, 1.0, 0.0],
            fov_y: (2.0 * f32::atan2(f, 2.75 * f)).to_degrees(),
            w,
            h,
        }
    }
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Screen position (x, y, view-space z: larger is nearer) and view-space normal of every vertex under the camera.
fn project(parts: &[Part], c: &Camera) -> Vec<Vec<([f32; 3], [f32; 3])>> {
    let z = norm([c.eye[0] - c.focus[0], c.eye[1] - c.focus[1], c.eye[2] - c.focus[2]]);
    let x = norm(cross(c.up, z));
    let y = cross(z, x);
    let ys = 1.0 / (c.fov_y.to_radians() / 2.0).tan();
    let xs = ys / (c.w as f32 / c.h as f32);
    parts
        .iter()
        .map(|p| {
            p.verts
                .iter()
                .map(|vt| {
                    let d = [vt.pos[0] - c.eye[0], vt.pos[1] - c.eye[1], vt.pos[2] - c.eye[2]];
                    let q = [dot(d, x), dot(d, y), dot(d, z)];
                    let depth = (-q[2]).max(1e-4);
                    let nx = q[0] * xs / depth;
                    let ny = q[1] * ys / depth;
                    (
                        [(nx * 0.5 + 0.5) * c.w as f32, (0.5 - ny * 0.5) * c.h as f32, q[2]],
                        [dot(vt.nrm, x), dot(vt.nrm, y), dot(vt.nrm, z)],
                    )
                })
                .collect()
        })
        .collect()
}

/// How many rows of the picture's pixels one band of the render is. A thread takes the next band when it has done its one, so the threads
/// finish together whatever part of the box the figure fills (a band across its legs costs little, one across its head and arms a lot),
/// and a band's samples (a few hundred KB) stay in its thread's cache.
const BAND_ROWS: usize = 12;

/// The picture `rw` x `rh` that the `parts` make seen through a camera, from their screen points `tv` (in the samples of a view `ss` times
/// as large each way): drawn in bands of rows, a few threads taking one after another, each band filtered down to its rows of the picture
/// as soon as it is drawn (each pixel the mean of its ss x ss samples, colour weighted by alpha so that the transparent background does
/// not darken an edge). A band is whole pixels high, so no pixel has samples in two of them; the triangles each band draws are the ones
/// that reach it, in the order the parts and triangles come in, so it is drawn as the whole view in one go would draw it.
fn render_bands(parts: &[Part], tv: &[Vec<([f32; 3], [f32; 3])>], rw: usize, rh: usize, ss: usize, threads: usize) -> Vec<u8> {
    let (bw, bh) = (rw * ss, rh * ss);
    let v = View {
        yaw: 0.0,
        look: [0.0; 3],
        ppm: 1.0,
        at_x: 0.0,
        at_y: 0.0,
        w: bw,
        h: bh,
    };
    let rig = Rig::default();
    let band = BAND_ROWS.min(rh).max(1);
    let bands = rh.div_ceil(band);
    // each band's triangles: which it reaches, by the rows of samples its corners are in
    let mut reach: Vec<Vec<TriRef>> = vec![Vec::new(); bands];
    for (pi, (p, tv)) in parts.iter().zip(tv).enumerate() {
        for (ti, t) in p.tris.iter().enumerate() {
            let Some((lo, hi)) = rows_of(tv, t, bh) else { continue };
            for b in lo / (band * ss)..=hi / (band * ss) {
                reach[b].push((pi as u32, ti as u32));
            }
        }
    }
    let mut out = vec![0u8; rw * rh * 4];
    let work = Mutex::new(out.chunks_mut(band * rw * 4).enumerate());
    std::thread::scope(|s| {
        for _ in 0..threads.clamp(1, 16).min(bands) {
            let (work, reach, rig, v) = (&work, &reach, &rig, &v);
            s.spawn(move || {
                // one band's samples, drawn and filtered, over and over: the buffers are made once
                let mut img = vec![0u8; bw * band * ss * 4];
                let mut zb = vec![f32::MIN; bw * band * ss];
                let mut nearest = vec![NO_TRI; bw * band * ss];
                loop {
                    let Some((k, rows)) = work.lock().unwrap_or_else(|e| e.into_inner()).next() else {
                        break;
                    };
                    let (y0, n) = (k * band * ss, rows.len() / (rw * 4) * ss);
                    let (img, zb, nearest) = (&mut img[..bw * n * 4], &mut zb[..bw * n], &mut nearest[..bw * n]);
                    zb.fill(f32::MIN);
                    nearest.fill(NO_TRI);
                    if ss == 1 {
                        rows.fill(0);
                        raster_tris(parts, tv, &reach[k], v, rig, rows, zb, nearest, bw, 0, y0, y0 + n);
                    } else {
                        img.fill(0);
                        raster_tris(parts, tv, &reach[k], v, rig, img, zb, nearest, bw, 0, y0, y0 + n);
                        filter(img, bw, rows, rw, ss);
                    }
                }
            });
        }
    });
    out
}

/// The first and last of the `h` rows of samples a triangle with these corners can reach (the rows `Tri::new` takes it to), or None
/// when it can reach none or one of its corners is not a vertex.
fn rows_of(tv: &[([f32; 3], [f32; 3])], t: &[u32; 3], h: usize) -> Option<(usize, usize)> {
    let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
    if a >= tv.len() || b >= tv.len() || c >= tv.len() {
        return None;
    }
    let ys = [tv[a].0[1], tv[b].0[1], tv[c].0[1]];
    let lo = floor(ys.iter().copied().fold(f32::MAX, f32::min)).max(0.0);
    let hi = ceil(ys.iter().copied().fold(f32::MIN, f32::max)).min(h as f32 - 1.0);
    (lo <= hi).then_some((lo as usize, hi as usize))
}

/// The samples `img` (`bw` wide, the first row the first of `ss` rows to a pixel) filtered down into the rows `out` of pixels `rw` wide.
fn filter(img: &[u8], bw: usize, out: &mut [u8], rw: usize, ss: usize) {
    let n = (ss * ss) as u32;
    for (y, row) in out.chunks_mut(rw * 4).enumerate() {
        for x in 0..rw {
            let mut acc = [0u32; 4];
            for sy in 0..ss {
                for sx in 0..ss {
                    let o = ((y * ss + sy) * bw + x * ss + sx) * 4;
                    let a = img[o + 3] as u32;
                    for k in 0..3 {
                        acc[k] += img[o + k] as u32 * a / 255;
                    }
                    acc[3] += a;
                }
            }
            // (no alpha at all in the pixel's samples: the pixel is the transparent black it begins as, and most of a figure's box is)
            if acc[3] == 0 {
                continue;
            }
            let o = x * 4;
            row[o + 3] = (acc[3] / n) as u8;
            for k in 0..3 {
                if let Some(v) = (acc[k] * 255).checked_div(acc[3]) {
                    row[o + k] = v.min(255) as u8;
                }
            }
        }
    }
}

/// The parts seen through `c` on a transparent background (RGBA); with `ss` > 1 drawn that many times larger and box-filtered down.
pub fn render_camera(parts: &[Part], c: &Camera, ss: usize, threads: usize) -> Vec<u8> {
    let ss = ss.max(1);
    let big = Camera {
        w: c.w * ss,
        h: c.h * ss,
        ..*c
    };
    render_bands(parts, &project(parts, &big), c.w, c.h, ss, threads)
}

/// `render_camera` for only the `region` (x, y, width, height, in the camera's own pixels) of the picture: what a live view of a figure
/// that fills a small part of a big box costs. The pixels are those the whole picture has there.
pub fn render_camera_region(parts: &[Part], c: &Camera, region: [usize; 4], ss: usize, threads: usize) -> Vec<u8> {
    let ss = ss.max(1);
    let [rx, ry, rw, rh] = region;
    let big = Camera {
        w: c.w * ss,
        h: c.h * ss,
        ..*c
    };
    let mut tv = project(parts, &big);
    let (ox, oy) = ((rx * ss) as f32, (ry * ss) as f32);
    for part in tv.iter_mut() {
        for (p, _) in part.iter_mut() {
            p[0] -= ox;
            p[1] -= oy;
        }
    }
    render_bands(parts, &tv, rw, rh, ss, threads)
}

/// `render_camera_region` as it was: one picture `ss` times larger drawn by the rasterizer as it was (every triangle shaded in every
/// sample it passes the depth test in), in bands of sample rows, then filtered down by one thread. For the tests and `live_bench --check`
/// to hold the render to.
#[cfg(any(test, feature = "reference"))]
pub fn render_camera_region_as_it_was(parts: &[Part], c: &Camera, region: [usize; 4], ss: usize, threads: usize) -> Vec<u8> {
    let ss = ss.max(1);
    let [rx, ry, rw, rh] = region;
    let big = Camera {
        w: c.w * ss,
        h: c.h * ss,
        ..*c
    };
    let mut tv = project(parts, &big);
    let (ox, oy) = ((rx * ss) as f32, (ry * ss) as f32);
    for part in tv.iter_mut() {
        for (p, _) in part.iter_mut() {
            p[0] -= ox;
            p[1] -= oy;
        }
    }
    let (bw, bh) = (rw * ss, rh * ss);
    let v = View {
        yaw: 0.0,
        look: [0.0; 3],
        ppm: 1.0,
        at_x: 0.0,
        at_y: 0.0,
        w: bw,
        h: bh,
    };
    let mut img = vec![0u8; bw * bh * 4];
    let mut zb = vec![f32::MIN; bw * bh];
    let rig = Rig::default();
    let rows = bh.div_ceil(threads.clamp(1, 16)).max(1);
    std::thread::scope(|s| {
        for (k, (ib, zbb)) in img.chunks_mut(rows * bw * 4).zip(zb.chunks_mut(rows * bw)).enumerate() {
            let (tv, rig, v) = (&tv, &rig, &v);
            s.spawn(move || {
                let y0 = k * rows;
                super::reference::raster_in_turn(parts, tv, v, rig, ib, zbb, bw, 0, y0, (y0 + rows).min(bh));
            });
        }
    });
    if ss == 1 {
        return img;
    }
    let mut out = vec![0u8; rw * rh * 4];
    let n = (ss * ss) as u32;
    for y in 0..rh {
        for x in 0..rw {
            let mut acc = [0u32; 4];
            for sy in 0..ss {
                for sx in 0..ss {
                    let o = ((y * ss + sy) * bw + x * ss + sx) * 4;
                    let a = img[o + 3] as u32;
                    for k in 0..3 {
                        acc[k] += img[o + k] as u32 * a / 255;
                    }
                    acc[3] += a;
                }
            }
            let o = (y * rw + x) * 4;
            out[o + 3] = (acc[3] / n) as u8;
            for k in 0..3 {
                if let Some(v) = (acc[k] * 255).checked_div(acc[3]) {
                    out[o + k] = v.min(255) as u8;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::tests::{figure, Lcg};
    use super::*;

    /// A figure of made-up parts, in world space this time (the camera projects it): standing about the focus, layers of it in front of
    /// each other, with a transparent part.
    fn standing(seed: u64) -> Vec<Part> {
        let mut r = Lcg(seed);
        let mut parts = figure(&mut r, 1, 1);
        for p in &mut parts {
            for v in &mut p.verts {
                v.pos = [r.range(-0.5, 0.5), r.range(0.0, 1.8), r.range(-0.4, 0.4)];
            }
        }
        parts
    }

    #[test]
    fn a_picture_drawn_in_bands_and_filtered_in_them_is_the_picture_drawn_whole() {
        let cam = Camera::custom([-1.435, 0.89, 3.4645], [0.0, 0.89, 0.0], [0.0, 1.0, 0.0], 64, 64);
        let region = [9, 5, 37, 52];
        for seed in 1..=2u64 {
            let parts = standing(seed);
            for ss in [1, 2, 3] {
                let whole = render_camera_region_as_it_was(&parts, &cam, region, ss, 1);
                assert!(whole.chunks(4).any(|p| p[3] > 0), "seed {seed}, ss {ss}: the figure is in the picture");
                for threads in [1, 2, 3, 5, 16, 100] {
                    assert!(
                        render_camera_region(&parts, &cam, region, ss, threads) == whole,
                        "seed {seed}, ss {ss}, {threads} threads: the pictures differ"
                    );
                }
                // the whole box is the region that is all of it
                let all = render_camera(&parts, &cam, ss, 3);
                assert!(
                    all == render_camera_region_as_it_was(&parts, &cam, [0, 0, 64, 64], ss, 4),
                    "seed {seed}, ss {ss}: the whole box differs"
                );
                // and the region is what the whole box has there
                for (y, row) in render_camera_region(&parts, &cam, region, ss, 2).chunks(region[2] * 4).enumerate() {
                    let at = ((region[1] + y) * 64 + region[0]) * 4;
                    assert!(
                        row == &all[at..at + region[2] * 4],
                        "seed {seed}, ss {ss}: row {y} of the region is not the box's"
                    );
                }
            }
        }
    }
}
