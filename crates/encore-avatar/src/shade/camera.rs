//! A perspective camera for the avatar renderer, built as the dash builds the one its XuiAvatar control draws with.

use super::{norm, raster, Part, Rig, View};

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

/// The parts seen through `c` on a transparent background (RGBA); with `ss` > 1 drawn that many times larger and box-filtered down.
pub fn render_camera(parts: &[Part], c: &Camera, ss: usize, threads: usize) -> Vec<u8> {
    let ss = ss.max(1);
    let big = Camera {
        w: c.w * ss,
        h: c.h * ss,
        ..*c
    };
    let tv = project(parts, &big);
    let v = View {
        yaw: 0.0,
        look: [0.0; 3],
        ppm: 1.0,
        at_x: 0.0,
        at_y: 0.0,
        w: big.w,
        h: big.h,
    };
    let mut img = vec![0u8; big.w * big.h * 4];
    let mut zb = vec![f32::MIN; big.w * big.h];
    let rig = Rig::default();
    let threads = threads.clamp(1, 16);
    let rows = big.h.div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (k, (ib, zbb)) in img.chunks_mut(rows * big.w * 4).zip(zb.chunks_mut(rows * big.w)).enumerate() {
            let (tv, rig, v) = (&tv, &rig, &v);
            let y0 = k * rows;
            let y1 = (y0 + rows).min(big.h);
            s.spawn(move || raster(parts, tv, v, rig, ib, zbb, big.w, 0, y0, y1));
        }
    });
    if ss == 1 {
        return img;
    }
    let mut out = vec![0u8; c.w * c.h * 4];
    let n = (ss * ss) as u32;
    for y in 0..c.h {
        for x in 0..c.w {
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
            let o = (y * c.w + x) * 4;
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
    let threads = threads.clamp(1, 16);
    let rows = bh.div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (k, (ib, zbb)) in img.chunks_mut(rows * bw * 4).zip(zb.chunks_mut(rows * bw)).enumerate() {
            let (tv, rig, v) = (&tv, &rig, &v);
            let y0 = k * rows;
            let y1 = (y0 + rows).min(bh);
            s.spawn(move || raster(parts, tv, v, rig, ib, zbb, bw, 0, y0, y1));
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
