//! Work off the UI thread: building an avatar's parts from its manifest, rendering the posed avatar, and
//! rendering item previews. Each worker serves the newest request; previews are served newest first.

use crate::editor::data::{Data, Pose};
use crate::{avatar, shade, skeleton};
use eframe::egui;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread::JoinHandle;

pub type Bounds = ([f32; 3], [f32; 3]);

/// Keeps only the newest value put in, until it is closed.
struct Latest<T> {
    /// (the newest value, closed)
    slot: Mutex<(Option<T>, bool)>,
    cv: Condvar,
}

impl<T> Latest<T> {
    fn new() -> Arc<Self> {
        Arc::new(Latest {
            slot: Mutex::new((None, false)),
            cv: Condvar::new(),
        })
    }
    fn put(&self, v: T) {
        self.slot.lock().unwrap().0 = Some(v);
        self.cv.notify_one();
    }
    /// The newest value, waiting for one; None once closed.
    fn take(&self) -> Option<T> {
        let mut g = self.slot.lock().unwrap();
        loop {
            if g.1 {
                return None;
            }
            if let Some(v) = g.0.take() {
                return Some(v);
            }
            g = self.cv.wait(g).unwrap();
        }
    }
    fn close(&self) {
        self.slot.lock().unwrap().1 = true;
        self.cv.notify_all();
    }
}

/// An avatar's parts in the bind pose, with the bounds the camera frames.
pub struct Built {
    pub seq: u64,
    pub parts: Arc<Vec<shade::Part>>,
    pub full: Bounds,
    pub head: Option<Bounds>,
    pub err: Option<String>,
}

pub fn build(data: &Data, cache: &mut avatar::Cache, seq: u64, m: &[u8], look: &avatar::Look) -> Built {
    match avatar::build_with(m, &data.toc, cache, look) {
        Ok((parts, _)) => {
            let full = shade::bounds(&parts);
            let head = parts.iter().find(|p| p.mask == 1).map(|p| shade::bounds(std::slice::from_ref(p)));
            Built {
                seq,
                parts: Arc::new(parts),
                full,
                head,
                err: None,
            }
        }
        Err(e) => Built {
            seq,
            parts: Arc::new(Vec::new()),
            full: ([0.0; 3], [0.0; 3]),
            head: None,
            err: Some(e),
        },
    }
}

pub struct Builder {
    req: Arc<Latest<(u64, Vec<u8>, avatar::Look)>>,
    pub rx: mpsc::Receiver<Built>,
    worker: Option<JoinHandle<()>>,
}

impl Builder {
    pub fn new(data: Arc<Data>, ctx: egui::Context) -> Builder {
        let req: Arc<Latest<(u64, Vec<u8>, avatar::Look)>> = Latest::new();
        let (tx, rx) = mpsc::channel();
        let r = req.clone();
        let worker = std::thread::spawn(move || {
            let mut cache = avatar::Cache::default();
            while let Some((seq, m, look)) = r.take() {
                if tx.send(build(&data, &mut cache, seq, &m, &look)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        Builder {
            req,
            rx,
            worker: Some(worker),
        }
    }

    pub fn request(&self, seq: u64, m: Vec<u8>, look: avatar::Look) {
        self.req.put((seq, m, look));
    }
}

/// The worker stops after what it is building and is joined, so a closed editor leaves no thread holding the pack.
impl Drop for Builder {
    fn drop(&mut self) {
        self.req.close();
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

/// Builds avatars one after another in the order asked (the start screen's lineup, as its buttons load their
/// models), each answered with the key it was asked under.
pub struct Many {
    tx: Option<mpsc::Sender<(u64, Vec<u8>)>>,
    pub rx: mpsc::Receiver<(u64, Built)>,
    workers: Vec<JoinHandle<()>>,
}

impl Many {
    /// Builders side by side, up to one per lineup button: the console's seven buttons each ask for their model
    /// in their own state 0 at the same moment, so one builder working through them in turn would start every
    /// run on later than the one before it.
    pub fn new(data: Arc<Data>, ctx: egui::Context) -> Many {
        let (tx, req) = mpsc::channel::<(u64, Vec<u8>)>();
        let req = Arc::new(Mutex::new(req));
        let (out, rx) = mpsc::channel();
        let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 7);
        let mut workers = Vec::new();
        for _ in 0..n {
            let (req, out, data, ctx) = (req.clone(), out.clone(), data.clone(), ctx.clone());
            workers.push(std::thread::spawn(move || {
                let mut cache = avatar::Cache::default();
                loop {
                    let next = req.lock().map(|r| r.recv());
                    let Ok(Ok((key, m))) = next else { return };
                    let b = build(&data, &mut cache, key, &m, &avatar::Look::default());
                    if out.send((key, b)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            }));
        }
        Many { tx: Some(tx), rx, workers }
    }

    pub fn request(&self, key: u64, m: Vec<u8>) {
        if let Some(tx) = &self.tx {
            let _ = tx.send((key, m));
        }
    }
}

/// The request channel closes, so each builder ends after the avatar it is on (the ones not started are dropped), and is joined.
impl Drop for Many {
    fn drop(&mut self) {
        self.tx = None;
        for w in self.workers.drain(..) {
            let _ = w.join();
        }
    }
}

/// Body size as the skinning needs it: per-bone scales and the root position factor.
pub struct Size {
    pub scale: Vec<[f32; 3]>,
    pub root: f32,
}

impl Size {
    pub fn new(width: f32, height: f32, female: bool) -> Size {
        let (scale, root) = skeleton::body_size(width, height, female);
        Size { scale, root }
    }
}

/// Every bone's rotation and position (the skeleton in `pose`, None: the bind pose, at body `size`).
fn posed_bones(bones: &[skeleton::Bone], pose: Option<&Pose>, size: &Size) -> Vec<([[f32; 3]; 3], [f32; 3])> {
    let n = bones.len();
    let mut rot = vec![[0.0, 0.0, 0.0, 1.0]; n];
    let mut dt = vec![[0.0; 3]; n];
    if let Some(p) = pose {
        for (i, &(t, r)) in p.iter().enumerate().take(n) {
            dt[i] = t;
            rot[i] = r;
        }
    }
    skeleton::pose_scaled(bones, &rot, &dt, &size.scale, size.root)
}

/// The parts skinned to a pose (None: the bind pose) and body size.
pub fn pose_parts(data: &Data, parts: &[shade::Part], pose: Option<&Pose>, size: &Size) -> Vec<shade::Part> {
    let posed = posed_bones(&data.bones, pose, size);
    parts
        .iter()
        .map(|p| {
            let mut q = p.clone();
            for v in q.verts.iter_mut() {
                let (pos, nrm) = skeleton::skin_m(&data.bind, &posed, &v.skin, v.pos, v.nrm);
                v.pos = pos;
                v.nrm = nrm;
            }
            q
        })
        .collect()
}

/// An avatar's parts skinned to one pose after another, as the live avatar does sixty times a second: `pose_parts` copies every part
/// each time (a texture coordinate list for each vertex too), where this copies them once and a pose only writes each vertex's position
/// and normal again, from its bind-pose ones.
pub struct Posing {
    parts: Vec<shade::Part>,
    /// Every vertex's position and normal in the bind pose, part by part.
    bind: Vec<Vec<([f32; 3], [f32; 3])>>,
}

impl Posing {
    /// `parts`: the avatar's parts in the bind pose (`Built::parts`).
    pub fn new(parts: &[shade::Part]) -> Posing {
        Posing {
            parts: parts.to_vec(),
            bind: parts.iter().map(|p| p.verts.iter().map(|v| (v.pos, v.nrm)).collect()).collect(),
        }
    }

    /// The parts skinned to `pose` (None: the bind pose) and body `size`, as `pose_parts` has them.
    pub fn pose(&mut self, data: &Data, pose: Option<&Pose>, size: &Size) -> &[shade::Part] {
        self.pose_bones(&data.bones, &data.bind, pose, size)
    }

    /// `pose` for a skeleton and its bind positions given as they are.
    pub fn pose_bones(&mut self, bones: &[skeleton::Bone], bind: &[[f32; 3]], pose: Option<&Pose>, size: &Size) -> &[shade::Part] {
        let posed = posed_bones(bones, pose, size);
        for (part, from) in self.parts.iter_mut().zip(&self.bind) {
            for (v, &(pos, nrm)) in part.verts.iter_mut().zip(from) {
                (v.pos, v.nrm) = skeleton::skin_m(bind, &posed, &v.skin, pos, nrm);
            }
        }
        &self.parts
    }
}

/// Where a bone ends up at rest with a body size (the camera follows the head this way).
pub fn rest_bone(data: &Data, size: &Size, bone: usize) -> [f32; 3] {
    let n = data.bones.len();
    let posed = skeleton::pose_scaled(&data.bones, &vec![[0.0, 0.0, 0.0, 1.0]; n], &vec![[0.0; 3]; n], &size.scale, size.root);
    posed.get(bone).map(|p| p.1).unwrap_or([0.0; 3])
}

pub struct Frame {
    pub rgba: Vec<u8>,
    pub w: usize,
    pub h: usize,
    /// The canvas rectangle (x, y, w, h) the image covers.
    pub rect: [f32; 4],
}

pub struct RenderJob {
    pub parts: Arc<Vec<shade::Part>>,
    pub pose: Pose,
    pub size: Size,
    pub view: shade::View,
    pub rect: [f32; 4],
}

pub struct Renderer {
    req: Arc<Latest<RenderJob>>,
    pub rx: mpsc::Receiver<Frame>,
    worker: Option<JoinHandle<()>>,
}

impl Renderer {
    pub fn new(data: Arc<Data>, ctx: egui::Context) -> Renderer {
        let req: Arc<Latest<RenderJob>> = Latest::new();
        let (tx, rx) = mpsc::channel();
        let r = req.clone();
        let worker = std::thread::spawn(move || {
            while let Some(j) = r.take() {
                let posed = pose_parts(&data, &j.parts, Some(&j.pose), &j.size);
                let rgba = shade::render_view(&posed, &j.view, 2);
                if tx
                    .send(Frame {
                        rgba,
                        w: j.view.w,
                        h: j.view.h,
                        rect: j.rect,
                    })
                    .is_err()
                {
                    return;
                }
                ctx.request_repaint();
            }
        });
        Renderer {
            req,
            rx,
            worker: Some(worker),
        }
    }

    pub fn request(&self, j: RenderJob) {
        self.req.put(j);
    }
}

/// As Builder's: the worker stops after the frame it is on and is joined.
impl Drop for Renderer {
    fn drop(&mut self) {
        self.req.close();
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

/// How a preview frames what it shows.
#[derive(Clone, Copy, Debug)]
pub enum Framing {
    /// Everything, fitted, turned by `yaw`.
    Fit { yaw: f32 },
    /// The head, between fractions `y0` and `y1` of its height, centred `dx` head-widths sideways and `dz` head-depths forwards.
    Head { yaw: f32, y0: f32, y1: f32, dx: f32, dz: f32 },
    /// Standing on the bottom edge, `metres` tall from the feet up.
    Stand { yaw: f32, metres: f32 },
}

#[derive(Clone)]
pub struct Shot {
    pub key: u64,
    /// A manifest with only what the preview shows.
    pub m: Vec<u8>,
    pub look: avatar::Look,
    pub pose: Option<Arc<Pose>>,
    pub size: (f32, f32, bool),
    pub framing: Framing,
    /// Mirrored in x: the earrings, wristwear and rings pages pre-multiply their previews' transform by
    /// diag(-1, 1, 1) when the page's avatar wears that kind of item on the other side (0x920df708).
    pub mirror: bool,
    pub w: usize,
    pub h: usize,
}

/// The size of the pictures a saved avatar goes out with: its whole body standing (the server's body picture) and its head.
pub const BODY_PICTURE: (usize, usize) = (256, 512);
pub const HEAD_PICTURE: usize = 256;

/// A saved avatar's pictures, RGBA over transparency: its whole body standing in the editor's idle pose (BODY_PICTURE, two metres
/// from the feet up) and its head facing front (HEAD_PICTURE square, in the bind pose as the face pages' previews are).
pub fn portraits(data: &Data, m: &[u8], look: &avatar::Look) -> (Vec<u8>, Vec<u8>) {
    let size = crate::editor::edit::size(m);
    let female = crate::editor::edit::female(m);
    let idle = data.clips.get("idle_n_look_up").map(|c| Arc::new(c.pose(0.0)));
    let mut cache = avatar::Cache::default();
    let body = Shot {
        key: 0,
        m: m.to_vec(),
        look: look.clone(),
        pose: idle,
        size: (size.0, size.1, female),
        framing: Framing::Stand { yaw: 0.0, metres: 2.0 },
        mirror: false,
        w: BODY_PICTURE.0,
        h: BODY_PICTURE.1,
    };
    let head = Shot {
        pose: None,
        framing: Framing::Head {
            yaw: 0.0,
            y0: -0.15,
            y1: 1.25,
            dx: 0.0,
            dz: 0.0,
        },
        w: HEAD_PICTURE,
        h: HEAD_PICTURE,
        ..body.clone()
    };
    (shoot(data, &mut cache, &body), shoot(data, &mut cache, &head))
}

pub fn key_of(m: &[u8], look: &avatar::Look, salt: u64) -> u64 {
    let mut h = DefaultHasher::new();
    m.hash(&mut h);
    let mut p: Vec<(usize, usize)> = look.palettes.iter().map(|(a, b)| (*a, *b)).collect();
    p.sort();
    p.hash(&mut h);
    salt.hash(&mut h);
    h.finish()
}

/// Renders a preview (RGBA, transparent background).
pub fn shoot(data: &Data, cache: &mut avatar::Cache, s: &Shot) -> Vec<u8> {
    let b = build(data, cache, 0, &s.m, &s.look);
    let size = Size::new(s.size.0, s.size.1, s.size.2);
    let mut parts = pose_parts(data, &b.parts, s.pose.as_deref(), &size);
    if s.mirror {
        for p in parts.iter_mut() {
            for v in p.verts.iter_mut() {
                v.pos[0] = -v.pos[0];
                v.nrm[0] = -v.nrm[0];
            }
        }
    }
    let (w, h) = (s.w as f32, s.h as f32);
    let view = match s.framing {
        Framing::Fit { yaw } => {
            let (sn, c) = yaw.to_radians().sin_cos();
            let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
            let mut zc = (0.0, 0usize);
            for p in &parts {
                for v in &p.verts {
                    let x = v.pos[0] * c + v.pos[2] * sn;
                    lo = [lo[0].min(x), lo[1].min(v.pos[1])];
                    hi = [hi[0].max(x), hi[1].max(v.pos[1])];
                    zc = (zc.0 + v.pos[2], zc.1 + 1);
                }
            }
            if zc.1 == 0 {
                return vec![0; s.w * s.h * 4];
            }
            let ext = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-4);
            // The centre in turned space, mapped back: x' = x c + z s with z at the mean depth.
            let (xm, ym) = ((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0);
            let zm = zc.0 / zc.1 as f32;
            let look = if c.abs() > 1e-3 {
                [(xm - zm * sn) / c, ym, zm]
            } else {
                [0.0, ym, (xm) / sn]
            };
            shade::View {
                yaw,
                look,
                ppm: w.min(h) * 0.86 / ext,
                at_x: w / 2.0,
                at_y: h / 2.0,
                w: s.w,
                h: s.h,
            }
        }
        Framing::Head { yaw, y0, y1, dx, dz } => {
            let hb = parts
                .iter()
                .find(|p| p.mask == 1)
                .map(|p| shade::bounds(std::slice::from_ref(p)))
                .unwrap_or(shade::bounds(&parts));
            let (lo, hi) = hb;
            let hy = hi[1] - lo[1];
            let span = ((y1 - y0) * hy).max(1e-4);
            let look = [
                (lo[0] + hi[0]) / 2.0 + dx * (hi[0] - lo[0]),
                lo[1] + hy * (y0 + y1) / 2.0,
                (lo[2] + hi[2]) / 2.0 + dz * (hi[2] - lo[2]),
            ];
            shade::View {
                yaw,
                look,
                ppm: h / span,
                at_x: w / 2.0,
                at_y: h / 2.0,
                w: s.w,
                h: s.h,
            }
        }
        Framing::Stand { yaw, metres } => {
            let (lo, hi) = shade::bounds(&parts);
            let look = [(lo[0] + hi[0]) / 2.0, lo[1], (lo[2] + hi[2]) / 2.0];
            shade::View {
                yaw,
                look,
                ppm: h * 0.96 / metres,
                at_x: w / 2.0,
                at_y: h * 0.98,
                w: s.w,
                h: s.h,
            }
        }
    };
    shade::render_view_on(&parts, &view, 2, 1)
}

/// Preview workers: requests wait in a stack (newest first), results come back by key.
pub struct Shots {
    /// (the requests, closed)
    queue: Arc<(Mutex<(Vec<Shot>, bool)>, Condvar)>,
    pub rx: mpsc::Receiver<(u64, usize, usize, Vec<u8>)>,
    workers: Vec<JoinHandle<()>>,
}

impl Shots {
    pub fn new(data: Arc<Data>, ctx: egui::Context, workers: usize) -> Shots {
        let queue: Arc<(Mutex<(Vec<Shot>, bool)>, Condvar)> = Arc::new((Mutex::new((Vec::new(), false)), Condvar::new()));
        let (tx, rx) = mpsc::channel();
        let mut handles = Vec::new();
        for _ in 0..workers.max(1) {
            let (q, tx, data, ctx) = (queue.clone(), tx.clone(), data.clone(), ctx.clone());
            handles.push(std::thread::spawn(move || {
                let mut cache = avatar::Cache::default();
                loop {
                    let s = {
                        let mut g = q.0.lock().unwrap();
                        loop {
                            if g.1 {
                                return;
                            }
                            if let Some(s) = g.0.pop() {
                                break s;
                            }
                            g = q.1.wait(g).unwrap();
                        }
                    };
                    let rgba = shoot(&data, &mut cache, &s);
                    if tx.send((s.key, s.w, s.h, rgba)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            }));
        }
        Shots { queue, rx, workers: handles }
    }

    pub fn request(&self, s: Shot) {
        let mut g = self.queue.0.lock().unwrap();
        g.0.retain(|x| x.key != s.key);
        g.0.push(s);
        self.queue.1.notify_one();
    }

    /// Drops requests not yet started.
    pub fn clear(&self) {
        self.queue.0.lock().unwrap().0.clear();
    }
}

/// The requests not started are dropped, each worker ends after the preview it is on, and is joined.
impl Drop for Shots {
    fn drop(&mut self) {
        {
            let mut g = self.queue.0.lock().unwrap();
            g.0.clear();
            g.1 = true;
        }
        self.queue.1.notify_all();
        for w in self.workers.drain(..) {
            let _ = w.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_latest_lets_its_worker_go() {
        let l: Arc<Latest<u32>> = Latest::new();
        l.put(1);
        l.put(2);
        assert_eq!(l.take(), Some(2), "only the newest value is kept");
        let w = {
            let l = l.clone();
            std::thread::spawn(move || {
                let mut got = Vec::new();
                while let Some(v) = l.take() {
                    got.push(v);
                }
                got
            })
        };
        l.close();
        assert!(w.join().unwrap().len() <= 1, "the worker ends once closed");
        assert_eq!(l.take(), None);
    }

    /// A figure of a three-bone chain with a part of five vertices, each tied to two bones.
    fn chain() -> (Vec<skeleton::Bone>, Vec<[f32; 3]>, Vec<shade::Part>, Size) {
        let bones = vec![
            skeleton::Bone {
                parent: None,
                t: [0.0, 0.9, 0.0],
                r: [0.0; 3],
            },
            skeleton::Bone {
                parent: Some(0),
                t: [0.0, 1.2, 0.0],
                r: [0.0; 3],
            },
            skeleton::Bone {
                parent: Some(1),
                t: [0.0, 1.5, 0.1],
                r: [0.0; 3],
            },
        ];
        let bind = skeleton::bind_positions(&bones);
        let vert = |k: usize| shade::Vert {
            pos: [0.1 * k as f32, 1.0 + 0.1 * k as f32, 0.05 * k as f32],
            nrm: [0.0, 0.6, 0.8],
            uv: vec![[0.1 * k as f32, 0.5]],
            col: [1.0; 3],
            alpha: 1.0,
            skin: [(k as u8 % 3, 0.7), ((k as u8 + 1) % 3, 0.3), (0, 0.0), (0, 0.0)],
        };
        let part = shade::Part {
            verts: (0..5).map(vert).collect(),
            tris: vec![[0, 1, 2], [2, 3, 4]],
            mat: shade::Mat::Body {
                colour: None,
                intensity: None,
                decal: None,
                cc: [[1.0; 3]; 3],
                reflect: None,
                transparency: None,
                env: None,
                rim: [0.0; 4],
            },
            mask: 0,
        };
        let size = Size::new(0.3, -0.2, false);
        (bones, bind, vec![part], size)
    }

    /// What `pose_parts` does to a figure, for a skeleton and its bind positions given as they are.
    fn skinned(bones: &[skeleton::Bone], bind: &[[f32; 3]], parts: &[shade::Part], pose: Option<&Pose>, size: &Size) -> Vec<shade::Part> {
        let posed = posed_bones(bones, pose, size);
        let mut out = parts.to_vec();
        for p in out.iter_mut() {
            for v in p.verts.iter_mut() {
                (v.pos, v.nrm) = skeleton::skin_m(bind, &posed, &v.skin, v.pos, v.nrm);
            }
        }
        out
    }

    #[test]
    fn a_figure_posed_in_place_is_the_one_posed_by_copying_pose_after_pose() {
        let (bones, bind, parts, size) = chain();
        let pose = |a: f32, b: f32| -> Pose {
            (0..3)
                .map(|i| ([0.0, 0.01 * i as f32, 0.0], skeleton::exp([a * (i + 1) as f32, b, 0.0])))
                .collect()
        };
        let (p1, p2) = (pose(0.2, 0.1), pose(-0.3, 0.25));
        let mut posing = Posing::new(&parts);
        // each pose is made from the bind pose, not from the one before it: going back to a pose gives that pose again
        for want in [Some(&p1), Some(&p2), None, Some(&p1), Some(&p1)] {
            let got = posing.pose_bones(&bones, &bind, want, &size).to_vec();
            let expect = skinned(&bones, &bind, &parts, want, &size);
            for (g, e) in got.iter().zip(&expect) {
                for (gv, ev) in g.verts.iter().zip(&e.verts) {
                    assert_eq!((gv.pos, gv.nrm), (ev.pos, ev.nrm));
                }
            }
        }
        assert!(
            posing.pose_bones(&bones, &bind, Some(&p2), &size)[0].verts[3].pos != parts[0].verts[3].pos,
            "a pose moves the vertices"
        );
        // what a pose does not move is the part as it was made
        let posed = posing.pose_bones(&bones, &bind, Some(&p2), &size);
        assert_eq!(posed[0].tris, parts[0].tris);
        assert_eq!(posed[0].verts[2].uv, parts[0].verts[2].uv);
        assert_eq!(posed[0].verts[2].skin, parts[0].verts[2].skin);
        // the figure it was made from is untouched
        let k = 3.0f32;
        assert_eq!(parts[0].verts[3].pos, [0.1 * k, 1.0 + 0.1 * k, 0.05 * k]);
    }
}
