//! The editor's 3D stage: one fixed camera and, per screen, a placement of the avatar in front of it.
//!
//! The camera never moves (FUN_920c5b58 builds it every frame). Its view is a left-handed look-at from (0,0,-2) to
//! the origin, then a translation of (-0.5,-0.75,0.5), which puts the eye at (0.5, 0.75, -2.5) looking straight
//! down +z. Its projection is a left-handed perspective with a 45 degree vertical field of view, aspect 16:9,
//! near 0.01 and far 200.
//!
//! The avatar's world matrix is RollPitchYaw(pitch, yaw, roll) x Translation(x, y, z). It comes from a table of
//! placements, one per screen id (0x92312a28, six floats each), that FUN_920c34f0 copies into the target. For
//! screens marked "corrected", y becomes (y - 1) * s + 1 with s = 0.9 + 0.1 (height + 1). While an overlay
//! (dialog) is open, the placement at 0x92314730 is used instead. Every frame the current placement moves towards
//! the target by t = min(6 dt, 0.1) (FUN_920c2650, a linear step on all six values).
//!
//! Model space here is the renderer's: x to the avatar's left (screen right when facing the viewer), y up, z out
//! of the avatar's front. Negating z gives the console's left-handed model, which faces the camera at yaw 0.

/// pitch, yaw, roll (radians), x, y, z.
pub type Place = [f32; 6];

/// The console camera's eye in its world.
pub const EYE: [f32; 3] = [0.5, 0.75, -2.5];

const MENU: Place = [0.0, -0.4685, 0.0, -0.5711, -0.021, 0.5734];
const FULL: Place = [0.0, -0.4685, 0.0, 0.4741, -0.021, 0.4958];
/// The overlay placement (0x92314730).
pub const OVERLAY: Place = [0.0, -0.4685, 0.0, 0.4741, -0.021, 0.1165];

/// A screen id's placement and whether its height is corrected (table 0x92312a28, jump table 0x92006bf0).
pub fn placement(screen: u32) -> (Place, bool) {
    match screen {
        2 | 4 | 7 | 9 | 0xd | 0x15 | 0x16 | 0x1d => (MENU, false),
        5 => ([-0.0582, -0.1853, -0.0223, 0.4741, 0.029, 0.8958], false),
        6 | 0x38 => ([0.0, -0.5598, 0.0, 0.4741, -0.407, -1.0191], true),
        8 => ([0.1347, -0.357, -0.0192, 0.4741, -0.3808, -1.1767], true),
        0xa => ([0.0, -1.0463, 0.0, 0.4741, -0.4271, -1.1696], true),
        0xb => ([0.0, -1.0246, 0.0, 0.4741, -0.4165, -1.13], true),
        0xc | 0xe | 0x1b | 0x39 | 0x3b | 0x3d | 0x3e => ([0.0594, -0.1668, -0.0196, 0.4741, -0.4125, -1.2403], true),
        0xf | 0x3c => ([0.0, -0.1914, 0.0, 0.4741, -0.3934, -0.9543], true),
        0x13 | 0x14 | 0x3a | 0x3f | 0x40 => ([0.039, -0.0286, -0.0193, 0.4741, -0.3894, -1.1612], true),
        0x17 => ([0.0, -0.3217, 0.0, 0.4741, -0.1591, -0.8451], true),
        0x18 => ([0.0318, -0.178, 0.0, 0.4741, 0.262, -0.9565], true),
        0x19 => ([-0.0401, -0.3327, 0.0466, 0.4741, 0.4099, -0.8343], false),
        0x1a => ([0.0, -0.8317, 0.0, 0.4741, -0.4596, -1.1165], true),
        0x20 => ([0.0, -0.8317, 0.0, 0.4741, -0.4198, -1.1165], true),
        0x21 => ([0.0, -0.15, 0.0, 0.4741, -0.4189, -1.1165], true),
        0x22 => ([0.0318, 0.9406, 0.0, 0.4741, 0.162, -0.9565], true),
        0x23 => ([0.0318, -2.0, 0.0, 0.4741, 0.262, -0.9565], true),
        0x24 => ([0.0318, -0.8153, 0.0, 0.4741, -0.1667, -0.9565], true),
        0x37 => ([-0.0582, -0.1853, -0.0223, 0.4741, -0.0814, -0.0655], true),
        _ => (FULL, false),
    }
}

/// The target placement for a screen with the avatar's height (manifest +8, -1..1).
pub fn target(screen: u32, height: f32) -> Place {
    let (mut p, corrected) = placement(screen);
    if corrected {
        let s = 0.9 + 0.1 * (height + 1.0);
        p[4] = (p[4] - 1.0) * s + 1.0;
    }
    p
}

/// One frame of the blend towards the target (FUN_920c2650).
pub fn step(cur: &mut Place, target: &Place, dt: f32) {
    let t = (6.0 * dt).min(0.1);
    for k in 0..6 {
        cur[k] += (target[k] - cur[k]) * t;
    }
}

type M4 = [[f32; 4]; 4];

fn mul(a: &M4, b: &M4) -> M4 {
    let mut r = [[0.0; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            r[i][j] = (0..4).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    r
}

/// RollPitchYaw as the console builds it, in row-vector form (v' = v R): roll, then pitch, then yaw.
fn roll_pitch_yaw(p: &Place) -> [[f32; 3]; 3] {
    let (sp, cp) = p[0].sin_cos();
    let (sy, cy) = p[1].sin_cos();
    let (sr, cr) = p[2].sin_cos();
    let rz = [[cr, sr, 0.0], [-sr, cr, 0.0], [0.0, 0.0, 1.0]];
    let rx = [[1.0, 0.0, 0.0], [0.0, cp, sp], [0.0, -sp, cp]];
    let ry = [[cy, 0.0, -sy], [0.0, 1.0, 0.0], [sy, 0.0, cy]];
    let m3 = |a: [[f32; 3]; 3], b: [[f32; 3]; 3]| {
        let mut r = [[0.0; 3]; 3];
        for i in 0..3 {
            for j in 0..3 {
                r[i][j] = (0..3).map(|k| a[i][k] * b[k][j]).sum();
            }
        }
        r
    };
    m3(m3(rz, rx), ry)
}

/// The renderer's model (with the turntable spin, degrees) to the console's world: a column-vector 4x4.
pub fn model_to_world(p: &Place, spin_deg: f32) -> M4 {
    let (s, c) = spin_deg.to_radians().sin_cos();
    let spin = [[c, 0.0, s, 0.0], [0.0, 1.0, 0.0, 0.0], [-s, 0.0, c, 0.0], [0.0, 0.0, 0.0, 1.0]];
    let flip = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, -1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
    let r = roll_pitch_yaw(p);
    let mut w = [[0.0; 4]; 4];
    for i in 0..3 {
        for j in 0..3 {
            w[i][j] = r[j][i];
        }
        w[i][3] = p[3 + i];
    }
    w[3][3] = 1.0;
    mul(&w, &mul(&flip, &spin))
}

/// The mirror's reflection, acting on the console's world (a column-vector 4x4).
///
/// FUN_920ef920 (the render of EditorBG's scnMirrorStencil, class AvatarMirrorSceneOverride) builds it from the
/// stencil scene's x position: a point P = (0.5 - (x - 8) * 0.02, 1, -1) (constants 0x92315094, 0x9231509c,
/// 0x92315098, 0x92315090, 0x923150a0) and the unit normal N of (-1.15, -0.15, 1.8) (0x9200c210, normalised
/// into 0x945bcd10), d = P.N; the matrix is I - 2 N N^T (0x92005ae0 = 2) with the translation -2 d N
/// (0x92005c40 = -2), so it reflects about the plane N.v + d = 0. 0x920c5580 puts it in front of the view
/// matrix (R x View, row vectors) before the avatar is drawn again, so it acts on world positions and the
/// view-space normals the avatar shaders light with.
pub fn reflection(stencil_x: f32) -> M4 {
    let p = [0.5 - (stencil_x - 8.0) * 0.02, 1.0, -1.0];
    let v = [-1.15f32, -0.15, 1.8];
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let n = v.map(|c| c / l);
    let d = p[0] * n[0] + p[1] * n[1] + p[2] * n[2];
    let mut r = [[0.0; 4]; 4];
    for i in 0..3 {
        for j in 0..3 {
            r[i][j] = (if i == j { 1.0 } else { 0.0 }) - 2.0 * n[i] * n[j];
        }
        r[i][3] = -2.0 * d * n[i];
    }
    r[3][3] = 1.0;
    r
}

/// A point through a column-vector 4x4 (affine).
pub fn apply(m: &M4, q: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|i| m[i][0] * q[0] + m[i][1] * q[1] + m[i][2] * q[2] + m[i][3])
}

/// The editor stage's world to clip space (column vectors): the camera at EYE with no rotation, 45 degrees.
fn view_proj(aspect: f32) -> M4 {
    let view = [
        [1.0, 0.0, 0.0, -EYE[0]],
        [0.0, 1.0, 0.0, -EYE[1]],
        [0.0, 0.0, 1.0, -EYE[2]],
        [0.0, 0.0, 0.0, 1.0],
    ];
    let (n, f) = (0.01f32, 200.0f32);
    let ys = 1.0 / (std::f32::consts::FRAC_PI_4 / 2.0).tan();
    let xs = ys / aspect;
    let a = f / (f - n);
    let proj = [[xs, 0.0, 0.0, 0.0], [0.0, ys, 0.0, 0.0], [0.0, 0.0, a, -n * a], [0.0, 0.0, 1.0, 0.0]];
    mul(&proj, &view)
}

/// `view_proj` with a world-space transform put in front of the view (the mirror's reflection).
pub fn view_proj_seen(aspect: f32, refl: Option<&M4>) -> M4 {
    match refl {
        Some(r) => mul(&view_proj(aspect), r),
        None => view_proj(aspect),
    }
}

/// Model to clip space (column vectors, as WGSL multiplies) and the matrix taking model normals to the lighting
/// space (x right, y up, z towards the viewer; the camera has no rotation, so that is the world with z negated),
/// with an optional world-space transform between the world and the view (the mirror's `reflection`).
pub fn matrices_seen(p: &Place, spin_deg: f32, aspect: f32, refl: Option<&M4>) -> (M4, M4) {
    let w = model_to_world(p, spin_deg);
    let w = match refl {
        Some(r) => mul(r, &w),
        None => w,
    };
    let mvp = mul(&view_proj(aspect), &w);
    let mut nrm = [[0.0; 4]; 4];
    for i in 0..3 {
        for j in 0..3 {
            nrm[i][j] = if i == 2 { -w[i][j] } else { w[i][j] };
        }
    }
    nrm[3][3] = 1.0;
    (mvp, nrm)
}

/// The start screen's camera (FUN_920b10f0, built once): the editor stage's view - LookAtLH from (0,0,-2) to the
/// origin, then T(-0.5, -0.75, 0.5) - with a PerspectiveFovLH of 45 degrees at the back buffer's aspect, near 1
/// and far 20 (0x92326c7c: pi/4, aspect, 1, 20).
pub fn lineup_view_proj(aspect: f32) -> M4 {
    let view = [
        [1.0, 0.0, 0.0, -EYE[0]],
        [0.0, 1.0, 0.0, -EYE[1]],
        [0.0, 0.0, 1.0, -EYE[2]],
        [0.0, 0.0, 0.0, 1.0],
    ];
    let (n, f) = (1.0f32, 20.0f32);
    let ys = 1.0 / (std::f32::consts::FRAC_PI_4 / 2.0).tan();
    let xs = ys / aspect;
    let a = f / (f - n);
    let proj = [[xs, 0.0, 0.0, 0.0], [0.0, ys, 0.0, 0.0], [0.0, 0.0, a, -n * a], [0.0, 0.0, 1.0, 0.0]];
    mul(&proj, &view)
}

/// A lineup avatar's world (0x920b2f14..0x920b3118): RotY(yaw) x T(pos), row vectors, in the console's world;
/// returned for the renderer's model (z negated) as a column-vector 4x4.
pub fn lineup_world(pos: [f32; 3], yaw: f32) -> M4 {
    let (s, c) = yaw.sin_cos();
    // XMMatrixRotationY in row form is [[c,0,-s],[0,1,0],[s,0,c]]; its transpose acts on columns.
    let r = [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]];
    let mut w = [[0.0; 4]; 4];
    for i in 0..3 {
        for j in 0..3 {
            // The model's z is the console's negated.
            w[i][j] = if j == 2 { -r[i][j] } else { r[i][j] };
        }
        w[i][3] = pos[i];
    }
    w[3][3] = 1.0;
    w
}

/// Model to clip space and the normal matrix for a world (column vectors), with a given view-projection.
pub fn matrices_world(w: &M4, view_proj: &M4) -> (M4, M4) {
    let mvp = mul(view_proj, w);
    let mut nrm = [[0.0; 4]; 4];
    for i in 0..3 {
        for j in 0..3 {
            nrm[i][j] = if i == 2 { -w[i][j] } else { w[i][j] };
        }
    }
    nrm[3][3] = 1.0;
    (mvp, nrm)
}

/// A world point in the model space of a world whose 3x3 part is orthonormal.
pub fn to_model(w: &M4, q: [f32; 3]) -> [f32; 3] {
    let d = [q[0] - w[0][3], q[1] - w[1][3], q[2] - w[2][3]];
    [0, 1, 2].map(|j| (0..3).map(|i| w[i][j] * d[i]).sum())
}

/// The start screen's floor (0x92312a80, FUN_920c41b0 while screen 3 is on top).
pub const LINEUP_FLOOR: f32 = -0.175;

/// FUN_920ae950: the bottom centre of an element on the 1280 x 720 canvas, unprojected through the start screen's
/// camera onto the floor y = -0.175.
pub fn canvas_to_floor(x: f32, y: f32, aspect: f32) -> [f32; 3] {
    let ys = 1.0 / (std::f32::consts::FRAC_PI_4 / 2.0).tan();
    let xs = ys / aspect;
    let (nx, ny) = (x / 640.0 - 1.0, 1.0 - y / 360.0);
    let d = [nx / xs, ny / ys, 1.0];
    let t = (LINEUP_FLOOR - EYE[1]) / d[1];
    [EYE[0] + t * d[0], LINEUP_FLOOR, EYE[2] + t * d[2]]
}

/// The yaw that turns an avatar at `p` to the camera (FUN_920b0290 via FUN_920fcb40): atan2(x - 0.5, z + 2.5),
/// plus 0.025 (0x92001d80).
pub fn face_camera(p: [f32; 3]) -> f32 {
    (p[0] - EYE[0]).atan2(p[2] - EYE[2]) + 0.025
}

/// A point of the console's world in the renderer's model space of the avatar (inverse of `model_to_world`).
pub fn world_to_model(p: &Place, spin_deg: f32, q: [f32; 3]) -> [f32; 3] {
    let w = model_to_world(p, spin_deg);
    let d = [q[0] - w[0][3], q[1] - w[1][3], q[2] - w[2][3]];
    // The 3x3 part is orthonormal (rotations and one reflection): its inverse is its transpose.
    [0, 1, 2].map(|j| (0..3).map(|i| w[i][j] * d[i]).sum())
}
