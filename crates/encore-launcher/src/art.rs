//! Drawing on the dash's design surface: 1280 x 720 units (the 360's 720p canvas), scaled uniformly into the window. Pictures come from the
//! 360 asset pack (encore_core::x360) as textures, drawn stretched, tinted (multiplied, as XUI's ColorFactor) or as nine-grids; text is
//! set in point sizes the way XUI sets them (a point is 4/3 of a unit on the 720p canvas).

use std::cell::RefCell;
use std::collections::HashMap;

use eframe::egui::{self, Align2, Color32, ColorImage, FontFamily, FontId, Mesh, Painter, Pos2, Rect, TextureHandle, TextureOptions, Vec2};
use encore_core::x360::Pack;

pub const W: f32 = 1280.0;
pub const H: f32 = 720.0;
/// XUI point size -> 720p units.
pub const PT: f32 = 4.0 / 3.0;

/// A rectangle in design units.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn r(x: f32, y: f32, w: f32, h: f32) -> R {
    R { x, y, w, h }
}

impl R {
    /// Scaled about its own centre (XUI's CenterPivot).
    pub fn scaled(self, sx: f32, sy: f32) -> R {
        let (w, h) = (self.w * sx, self.h * sy);
        R {
            x: self.x - (w - self.w) / 2.0,
            y: self.y - (h - self.h) / 2.0,
            w,
            h,
        }
    }
    pub fn moved(self, dx: f32, dy: f32) -> R {
        R {
            x: self.x + dx,
            y: self.y + dy,
            ..self
        }
    }
    pub fn grown(self, by: f32) -> R {
        r(self.x - by, self.y - by, self.w + 2.0 * by, self.h + 2.0 * by)
    }
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// Unmultiplied RGBA.
pub type Rgba = [u8; 4];

pub const fn rgb(r: u8, g: u8, b: u8) -> Rgba {
    [r, g, b, 255]
}

pub fn colour(c: Rgba, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], (c[3] as f32 * alpha.clamp(0.0, 1.0)).round() as u8)
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let f = |i: usize| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8;
    [f(0), f(1), f(2), f(3)]
}

/// The colour at `t` along gradient stops (position 0..1, colour), as XUI and CSS read them: flat before the first and after the last.
pub fn at(stops: &[(f32, Rgba)], t: f32) -> Rgba {
    let Some(first) = stops.first() else { return [0; 4] };
    if t <= first.0 {
        return first.1;
    }
    for w in stops.windows(2) {
        let ((p0, c0), (p1, c1)) = (w[0], w[1]);
        if t <= p1 {
            return if p1 > p0 { mix(c0, c1, (t - p0) / (p1 - p0)) } else { c1 };
        }
    }
    stops[stops.len() - 1].1
}

/// Segoe UI Bold was found (dash.rs add_fonts); without it Bold is drawn Regular.
pub static BOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Typefaces. The 360 sets the dash in Xbox TC (Regular here) and the page selector's unselected entries in Segoe Xbox Light; neither is
/// in the asset pack, so Segoe UI and Segoe UI Light from Windows stand in for them (egui's own font elsewhere).
#[derive(Clone, Copy, PartialEq)]
pub enum Face {
    Regular,
    Light,
    /// Segoe UI Bold: the FH2MP Guide's bold face (its pad-key badges).
    Bold,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Al {
    Start,
    Center,
    End,
}

/// The part of a `pic`-sized picture (w, h) that covers a `box_`-sized area with its shape kept: [left, top, right, bottom] in 0..1 of the
/// picture, cut in the middle top to bottom and at `x` across (0 keeps its left edge, 1 its right).
pub fn cover_uv(pic: [f32; 2], box_: [f32; 2], x: f32) -> [f32; 4] {
    let k = (box_[0] / pic[0]).max(box_[1] / pic[1]);
    let (u, v) = (box_[0] / (pic[0] * k), box_[1] / (pic[1] * k));
    let left = (1.0 - u) * x.clamp(0.0, 1.0);
    [left, (1.0 - v) / 2.0, left + u, (1.0 + v) / 2.0]
}

/// Whether `img` is a cut-out (a fifth or more of it see-through, as the garage's livery pictures are: the car on nothing) and, if it is,
/// its main colour: the commonest strong hue among its solid pixels (the livery's paint), averaged; grey-blue when it has no strong one.
pub fn cutout_colour(img: &image::RgbaImage) -> Option<Rgba> {
    let step = ((img.width() * img.height()) as f32 / 40_000.0).sqrt().max(1.0) as u32;
    let (mut clear, mut all) = (0u32, 0u32);
    let mut bins = [[0u64; 4]; 36];
    for y in (0..img.height()).step_by(step as usize) {
        for x in (0..img.width()).step_by(step as usize) {
            let [r, g, b, a] = img.get_pixel(x, y).0;
            all += 1;
            if a < 250 {
                clear += 1;
            }
            if a < 200 {
                continue;
            }
            let (rf, gf, bf) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
            let (mx, mn) = (rf.max(gf).max(bf), rf.min(gf).min(bf));
            if mx < 0.3 || (mx - mn) / mx < 0.45 {
                continue;
            }
            let d = mx - mn;
            let h = if mx == rf {
                ((gf - bf) / d).rem_euclid(6.0)
            } else if mx == gf {
                (bf - rf) / d + 2.0
            } else {
                (rf - gf) / d + 4.0
            };
            let bin = &mut bins[(h * 6.0) as usize % 36];
            bin[0] += r as u64;
            bin[1] += g as u64;
            bin[2] += b as u64;
            bin[3] += 1;
        }
    }
    if all == 0 || (clear as f32) < all as f32 * 0.2 {
        return None;
    }
    let top = bins.iter().max_by_key(|b| b[3]).filter(|b| b[3] > 0);
    Some(top.map_or(rgb(110, 130, 190), |b| rgb((b[0] / b[3]) as u8, (b[1] / b[3]) as u8, (b[2] / b[3]) as u8)))
}

/// The player's own picture: Encore's copy of the one the server shows (`<config>/gamerpic.png`, written by account.rs), drawn as
/// `OWN_PICTURE_NAME`. `OWN_PICTURE` says it is there; `PICTURE_VERSION` counts its changes, so the dash drops the old texture.
pub static OWN_PICTURE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub static PICTURE_VERSION: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub static OWN_PICTURE_PATH: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
pub const OWN_PICTURE_NAME: &str = "me:gamerpic";

/// The stock gamer picture `n` (the 360's, in the pack).
pub fn stock_picture(n: u32) -> String {
    format!("64_fffe07d10002{n:04x}0001{n:04x}.png", n = n.min(12))
}

/// The player's picture as the dash draws it: their own when Encore has it, else stock picture `n`.
pub fn player_picture(n: u32) -> String {
    if OWN_PICTURE.load(std::sync::atomic::Ordering::Relaxed) {
        OWN_PICTURE_NAME.to_string()
    } else {
        stock_picture(n)
    }
}

/// The pack's own larger drawings of some icons: the same drawing as the file named on the left, at a bigger size, drawn instead once the
/// icon is shown bigger than its file's pixels (a window above 720p), so the 360's pixels are not stretched. The pack's 32x, 64x and
/// 96x files of one name are drawn apart and are not always the same picture (ico_32x_network is a node graph, ico_64x_network a plug;
/// the arrow of ico_64x_Back sits smaller in its square), so only the pairs compared by eye and by alpha against the small file
/// (2026-11-17). Past the larger drawing's own size, its crisp copy is drawn (Art::hd). Lower case.
const LARGER: &[(&str, &str)] = &[
    ("ico_32x_changetheme.png", "ico_96x_changeTheme.png"),
    ("ico_32x_folder.png", "ico_96x_folder.png"),
    ("ico_32x_friend.png", "ico_64x_friend.png"),
    ("ico_32x_gamerpics.png", "ico_64x_gamerpics.png"),
    ("ico_32x_mu.png", "ico_64x_MU.png"),
    ("ico_32x_pc.png", "ico_96x_PC.png"),
    ("ico_64x_apps.png", "ico_96x_Apps.png"),
    ("ico_64x_controller.png", "ico_96x_controller.png"),
];

/// The larger drawing of picture `name` (LARGER), looked up by its file name.
pub fn larger(name: &str) -> Option<&'static str> {
    let file = name.rsplit('/').next()?.to_ascii_lowercase();
    LARGER.iter().find(|(small, _)| *small == file).map(|(_, big)| *big)
}

/// The pack's pictures as textures, loaded on first use.
pub struct Art {
    pub pack: Option<Pack>,
    /// lower-case file name -> pack path, dash's first, then xam's, the Guide's and the keyboard's
    names: HashMap<String, String>,
    tex: RefCell<HashMap<String, Option<TextureHandle>>>,
    /// A picture on disk that is a cut-out (a livery's car on nothing): its main colour, read when it loads (`cutout_colour`).
    cutouts: RefCell<HashMap<String, Option<Rgba>>>,
    pub segoe: bool,
    /// Cover art and key art (`art:<name>`): never in this repository; a folder on this PC (`ENCORE_ART_DIR`, else the cache's `art`).
    pub art_dir: Option<std::path::PathBuf>,
}

impl Art {
    pub fn new(pack: Option<Pack>, segoe: bool) -> Art {
        let mut names = HashMap::new();
        if let Some(p) = &pack {
            for module in ["dash", "xam", "hud", "huduiskin", "vk"] {
                let prefix = format!("pictures/{module}/");
                for n in p.files.keys().filter(|n| n.starts_with(&prefix)) {
                    names.entry(n[prefix.len()..].to_ascii_lowercase()).or_insert_with(|| n.clone());
                }
            }
        }
        Art {
            pack,
            names,
            tex: RefCell::new(HashMap::new()),
            cutouts: RefCell::new(HashMap::new()),
            segoe,
            art_dir: None,
        }
    }

    pub fn with_art_dir(mut self, d: Option<std::path::PathBuf>) -> Art {
        self.art_dir = d;
        self
    }

    /// Drops a picture's texture, so the next draw loads it again (the player's own picture after it changed).
    pub fn forget(&self, name: &str) {
        self.tex.borrow_mut().remove(name);
    }

    /// A picture drawn on a thread (the live avatar, liveavatar.rs; straight alpha): its texture made, or the pixels of the one there
    /// replaced.
    pub fn put(&self, ctx: &egui::Context, name: &str, size: [usize; 2], rgba: &[u8]) {
        let img = ColorImage::from_rgba_unmultiplied(size, rgba);
        let mut m = self.tex.borrow_mut();
        match m.get_mut(name) {
            Some(Some(t)) if t.size() == size => t.set(img, TextureOptions::LINEAR),
            _ => {
                m.insert(name.to_string(), Some(ctx.load_texture(name, img, TextureOptions::LINEAR)));
            }
        }
    }

    /// The crisp larger copy of picture `name` the pack carries (`pictures/hd/<module>/<file>`, built by `xurdump hd`), as a name `tex`
    /// loads: only flat one-colour icons have one.
    pub fn hd(&self, name: &str) -> Option<String> {
        let path = if name.contains('/') {
            format!("pictures/{name}")
        } else {
            self.names.get(&name.to_ascii_lowercase())?.clone()
        };
        let copy = format!("hd/{}", path.strip_prefix("pictures/")?);
        self.pack.as_ref()?.files.contains_key(&format!("pictures/{copy}")).then_some(copy)
    }

    /// A pack picture's file, as it is (a stock gamer picture to upload).
    pub fn picture_bytes(&self, name: &str) -> Option<Vec<u8>> {
        let p = self.names.get(&name.to_ascii_lowercase())?;
        self.pack.as_ref()?.bytes(p)
    }

    /// A picture on disk (`file:`) that is a cut-out: its main colour, for what is drawn behind it. None for a picture that fills its frame.
    pub fn cutout(&self, ctx: &egui::Context, name: &str) -> Option<Rgba> {
        let _ = self.tex(ctx, name)?;
        self.cutouts.borrow().get(name).copied().flatten()
    }

    /// A picture by file name (any module; case does not matter), or `module/name` for one module's.
    pub fn tex(&self, ctx: &egui::Context, name: &str) -> Option<TextureHandle> {
        if let Some(t) = self.tex.borrow().get(name) {
            return t.clone();
        }
        if name == OWN_PICTURE_NAME {
            let t = OWN_PICTURE_PATH.get().and_then(|p| image::open(p).ok()).map(|img| {
                let img = img.to_rgba8();
                let size = [img.width() as usize, img.height() as usize];
                ctx.load_texture(name, ColorImage::from_rgba_unmultiplied(size, img.as_raw()), TextureOptions::LINEAR)
            });
            self.tex.borrow_mut().insert(name.to_string(), t.clone());
            return t;
        }
        // a picture on disk (a news post's, downloaded by the dash), its format read from its bytes
        if let Some(path) = name.strip_prefix("file:") {
            let t = image::ImageReader::open(path)
                .ok()
                .and_then(|r| r.with_guessed_format().ok())
                .and_then(|r| r.decode().ok())
                .map(|img| {
                    let img = img.to_rgba8();
                    self.cutouts.borrow_mut().insert(name.to_string(), cutout_colour(&img));
                    let size = [img.width() as usize, img.height() as usize];
                    ctx.load_texture(
                        name,
                        ColorImage::from_rgba_unmultiplied(size, img.as_raw()),
                        TextureOptions::LINEAR_MIPMAP,
                    )
                });
            self.tex.borrow_mut().insert(name.to_string(), t.clone());
            return t;
        }
        if let Some(art) = name.strip_prefix("art:") {
            let t = self.art_dir.as_ref().and_then(|d| {
                let p = ["webp", "png", "jpg"]
                    .iter()
                    .map(|e| d.join(format!("{art}.{e}")))
                    .find(|p| p.is_file())?;
                let img = image::open(&p).ok()?.to_rgba8();
                let size = [img.width() as usize, img.height() as usize];
                Some(ctx.load_texture(
                    name,
                    ColorImage::from_rgba_unmultiplied(size, img.as_raw()),
                    TextureOptions::LINEAR_MIPMAP,
                ))
            });
            self.tex.borrow_mut().insert(name.to_string(), t.clone());
            return t;
        }
        let path = if name.contains('/') {
            Some(format!("pictures/{name}"))
        } else {
            self.names.get(&name.to_ascii_lowercase()).cloned()
        };
        let t = path.and_then(|p| {
            let bytes = self.pack.as_ref()?.bytes(&p)?;
            let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).ok()?.to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            let ci = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
            Some(ctx.load_texture(name, ci, TextureOptions::LINEAR_MIPMAP))
        });
        if t.is_none() {
            tracing::warn!(target: "dash", picture = name, pack = self.pack.is_some(), "art.missing");
        }
        self.tex.borrow_mut().insert(name.to_string(), t.clone());
        t
    }
}

/// One frame's drawing surface: design units -> window points.
pub struct Surface<'a> {
    pub p: Painter,
    pub origin: Pos2,
    pub s: f32,
    pub art: &'a Art,
    pub ctx: egui::Context,
}

trait LinearMipmap {
    const LINEAR_MIPMAP: TextureOptions;
}

impl LinearMipmap for TextureOptions {
    const LINEAR_MIPMAP: TextureOptions = TextureOptions {
        magnification: egui::TextureFilter::Linear,
        minification: egui::TextureFilter::Linear,
        wrap_mode: egui::TextureWrapMode::ClampToEdge,
        mipmap_mode: Some(egui::TextureFilter::Linear),
    };
}

impl<'a> Surface<'a> {
    /// The same surface scaled by `k` about the screen's centre (a whole screen moving toward the viewer).
    pub fn zoomed(&self, k: f32) -> Surface<'a> {
        Surface {
            p: self.p.clone(),
            origin: self.pos(640.0, 360.0) - Vec2::new(640.0, 360.0) * self.s * k,
            s: self.s * k,
            art: self.art,
            ctx: self.ctx.clone(),
        }
    }

    pub fn pos(&self, x: f32, y: f32) -> Pos2 {
        self.origin + Vec2::new(x, y) * self.s
    }

    pub fn rect(&self, a: R) -> Rect {
        Rect::from_min_size(self.pos(a.x, a.y), Vec2::new(a.w, a.h) * self.s)
    }

    /// Window point -> design units.
    pub fn design(&self, p: Pos2) -> (f32, f32) {
        let v = (p - self.origin) / self.s;
        (v.x, v.y)
    }

    pub fn fill(&self, a: R, c: Rgba, alpha: f32) {
        self.p.rect_filled(self.rect(a), 0.0, colour(c, alpha));
    }

    /// The same surface drawing only inside `a` (and inside what it was already cut to).
    pub fn clipped(&self, a: R) -> Surface<'a> {
        Surface {
            p: self.p.with_clip_rect(self.p.clip_rect().intersect(self.rect(a))),
            origin: self.origin,
            s: self.s,
            art: self.art,
            ctx: self.ctx.clone(),
        }
    }

    /// The part of the design plane the painter shows (the whole window, which may be wider or taller than 1280 x 720).
    pub fn visible(&self) -> R {
        let c = self.p.clip_rect();
        let (x0, y0) = self.design(c.min);
        let (x1, y1) = self.design(c.max);
        r(x0, y0, x1 - x0, y1 - y0)
    }

    /// A linear gradient at XUI's angle convention (-90: top to bottom, -45: from the top-left corner; 0: left to right), as XB360_DASH's
    /// pixel shader takes it (Shaders.h PSGradient): t = dot(uv - 0.5, axis) + 0.5 in the box's own 0..1 coordinates, clamped, so a
    /// slanted ramp holds its first stop in the corner it starts from and its last in the opposite one.
    pub fn gradient(&self, a: R, stops: &[(f32, Rgba)], angle: f32, alpha: f32) {
        if alpha <= 0.0 {
            return;
        }
        let rad = angle.to_radians();
        let d = Vec2::new(rad.cos(), -rad.sin());
        let t_of = |x: f32, y: f32| {
            let (u, v) = (if a.w > 0.0 { x / a.w } else { 0.0 }, if a.h > 0.0 { y / a.h } else { 0.0 });
            ((u - 0.5) * d.x + (v - 0.5) * d.y + 0.5).clamp(0.0, 1.0)
        };
        let mut m = Mesh::default();
        let vertical = d.x.abs() < 1e-4;
        let horizontal = d.y.abs() < 1e-4;
        // straight gradients split exactly at their stops; a slanted one is a grid fine enough to follow them
        let (xs, ys): (Vec<f32>, Vec<f32>) = if vertical || horizontal {
            let mut cuts: Vec<f32> = vec![0.0, 1.0];
            cuts.extend(stops.iter().map(|s| s.0).filter(|p| *p > 0.0 && *p < 1.0));
            cuts.sort_by(f32::total_cmp);
            cuts.dedup();
            let along = |len: f32, rev: bool| cuts.iter().map(|c| if rev { (1.0 - c) * len } else { c * len }).collect::<Vec<_>>();
            if vertical {
                (vec![0.0, a.w], along(a.h, d.y < 0.0))
            } else {
                (along(a.w, d.x < 0.0), vec![0.0, a.h])
            }
        } else {
            let n = 24;
            (
                (0..=n).map(|i| a.w * i as f32 / n as f32).collect(),
                (0..=n).map(|i| a.h * i as f32 / n as f32).collect(),
            )
        };
        let mut xs = xs;
        let mut ys = ys;
        xs.sort_by(f32::total_cmp);
        ys.sort_by(f32::total_cmp);
        let cols = xs.len() as u32;
        for &y in &ys {
            for &x in &xs {
                m.colored_vertex(self.pos(a.x + x, a.y + y), colour(at(stops, t_of(x, y)), alpha));
            }
        }
        for j in 0..ys.len() as u32 - 1 {
            for i in 0..cols - 1 {
                let k = j * cols + i;
                m.add_triangle(k, k + 1, k + cols);
                m.add_triangle(k + 1, k + cols + 1, k + cols);
            }
        }
        self.p.add(m);
    }

    /// An elliptical radial gradient filling `a` (stop 0 at the centre, 1 at the edge).
    pub fn radial(&self, a: R, stops: &[(f32, Rgba)], alpha: f32) {
        let (cx, cy) = (a.x + a.w / 2.0, a.y + a.h / 2.0);
        let seg = 48;
        let mut ring: Vec<f32> = stops.iter().map(|s| s.0).collect();
        if ring.first() != Some(&0.0) {
            ring.insert(0, 0.0);
        }
        let mut m = Mesh::default();
        m.colored_vertex(self.pos(cx, cy), colour(at(stops, 0.0), alpha));
        for (ri, &t) in ring.iter().enumerate().skip(1) {
            for k in 0..seg {
                let th = k as f32 / seg as f32 * std::f32::consts::TAU;
                m.colored_vertex(
                    self.pos(cx + th.cos() * a.w / 2.0 * t, cy + th.sin() * a.h / 2.0 * t),
                    colour(at(stops, t), alpha),
                );
            }
            let base = 1 + (ri as u32 - 1) * seg;
            for k in 0..seg {
                let (a0, a1) = (base + k, base + (k + 1) % seg);
                if ri == 1 {
                    m.add_triangle(0, a0, a1);
                } else {
                    let (b0, b1) = (a0 - seg, a1 - seg);
                    m.add_triangle(b0, a0, a1);
                    m.add_triangle(b0, a1, b1);
                }
            }
        }
        self.p.add(m);
    }

    /// `a` filled with `c` and blurred by a gaussian of `sigma` units: what XB360_DASH bakes with Pillow's GaussianBlur for a tile's
    /// shadow (hub_build.py bake_shadow). A box blurred by a gaussian is the product of two erf ramps, one across and one down, so it is
    /// drawn as a mesh whose vertices sit close together over the ramps. `k` gives each vertex's coverage (0..1) a final alpha.
    pub fn blurred(&self, a: R, sigma: f32, c: Rgba, k: &dyn Fn(f32) -> f32) {
        let sigma = sigma.max(0.01);
        let ramp = |lo: f32, hi: f32| {
            let mut v: Vec<f32> = Vec::new();
            for e in [lo, hi] {
                for i in -12..=12 {
                    v.push(e + i as f32 * sigma / 4.0);
                }
            }
            v.sort_by(f32::total_cmp);
            v.dedup_by(|x, y| (*x - *y).abs() < 0.01);
            v
        };
        let cover = |p: f32, lo: f32, hi: f32| {
            let q = std::f32::consts::SQRT_2 * sigma;
            0.5 * (erf((p - lo) / q) - erf((p - hi) / q))
        };
        let xs = ramp(a.x, a.x + a.w);
        let ys = ramp(a.y, a.y + a.h);
        let fx: Vec<f32> = xs.iter().map(|&x| cover(x, a.x, a.x + a.w)).collect();
        let fy: Vec<f32> = ys.iter().map(|&y| cover(y, a.y, a.y + a.h)).collect();
        let mut m = Mesh::default();
        let cols = xs.len() as u32;
        for (j, &y) in ys.iter().enumerate() {
            for (i, &x) in xs.iter().enumerate() {
                m.colored_vertex(self.pos(x, y), colour(c, k(fx[i] * fy[j])));
            }
        }
        for j in 0..ys.len() as u32 - 1 {
            for i in 0..cols - 1 {
                let q = j * cols + i;
                m.add_triangle(q, q + 1, q + cols);
                m.add_triangle(q + 1, q + cols + 1, q + cols);
            }
        }
        self.p.add(m);
    }

    /// What picture `name` is drawn with over `px` pixels: its own file while that has about as many (a tenth more is no visible
    /// stretch, and keeps a focused tile's 1.08 from switching files); past that the pack's larger drawing of it (LARGER) while that one
    /// has; past that the pack's crisp copy of the largest (Art::hd), where there is one.
    fn sharpest(&self, name: &str, px: f32) -> Option<TextureHandle> {
        let covers = |t: &TextureHandle| px <= t.size()[0].max(t.size()[1]) as f32 * 1.1;
        let own = self.art.tex(&self.ctx, name)?;
        if covers(&own) {
            return Some(own);
        }
        let (source, t) = match larger(name).and_then(|b| Some((b, self.art.tex(&self.ctx, b)?))) {
            Some(big) => big,
            None => (name, own),
        };
        if covers(&t) {
            return Some(t);
        }
        Some(self.art.hd(source).and_then(|c| self.art.tex(&self.ctx, &c)).unwrap_or(t))
    }

    /// A picture stretched over `a`, multiplied by `tint` (XUI's ColorFactor) and `alpha`; drawn from a bigger file once `a` covers more
    /// pixels than its own has (Surface::sharpest).
    pub fn image(&self, name: &str, a: R, tint: Rgba, alpha: f32) {
        if alpha <= 0.0 {
            return;
        }
        let px = a.w.max(a.h) * self.s * self.ctx.pixels_per_point();
        if let Some(t) = self.sharpest(name, px) {
            self.p.image(
                t.id(),
                self.rect(a),
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                colour(tint, alpha),
            );
        }
    }

    /// A picture filling `a` with its shape kept and its middle shown (CSS `object-fit: cover`, as the boards place art). -> whether it
    /// was there to draw.
    pub fn photo(&self, name: &str, a: R, alpha: f32) -> bool {
        self.photo_at(name, a, 0.5, alpha)
    }

    /// `photo` with the cut placed across: a picture wider than `a` keeps its left edge at `x` 0, its middle at 0.5, its right edge at 1.
    pub fn photo_at(&self, name: &str, a: R, x: f32, alpha: f32) -> bool {
        let Some(t) = self.art.tex(&self.ctx, name) else { return false };
        let [u0, v0, u1, v1] = cover_uv(t.size().map(|v| v as f32), [a.w, a.h], x);
        let uv = Rect::from_min_max(Pos2::new(u0, v0), Pos2::new(u1, v1));
        self.p.image(t.id(), self.rect(a), uv, colour([255, 255, 255, 255], alpha));
        true
    }

    /// A nine-grid: the picture's corners keep their size (`l t r b` in its pixels, drawn as units), its edges and centre stretch.
    #[allow(clippy::too_many_arguments)]
    pub fn nine(&self, name: &str, a: R, l: f32, t: f32, rr: f32, b: f32, centre: bool, tint: Rgba, alpha: f32) {
        self.nine_scaled(name, a, [l, t, rr, b], 1.0, centre, tint, alpha);
    }

    /// A nine-grid whose element is scaled by `k` (an XUI Scale): the picture is still cut `edges` pixels in, its corners are drawn `k`
    /// times as large.
    #[allow(clippy::too_many_arguments)]
    pub fn nine_scaled(&self, name: &str, a: R, edges: [f32; 4], k: f32, centre: bool, tint: Rgba, alpha: f32) {
        if alpha <= 0.0 {
            return;
        }
        let Some(tex) = self.art.tex(&self.ctx, name) else { return };
        let [tw, th] = tex.size().map(|v| v as f32);
        let [l, t, rr, b] = edges;
        let xs = [a.x, a.x + l * k, a.x + a.w - rr * k, a.x + a.w];
        let ys = [a.y, a.y + t * k, a.y + a.h - b * k, a.y + a.h];
        let us = [0.0, l / tw, 1.0 - rr / tw, 1.0];
        let vs = [0.0, t / th, 1.0 - b / th, 1.0];
        let c = colour(tint, alpha);
        let mut m = Mesh::with_texture(tex.id());
        for j in 0..3 {
            for i in 0..3 {
                if i == 1 && j == 1 && !centre {
                    continue;
                }
                let q = Rect::from_min_max(self.pos(xs[i], ys[j]), self.pos(xs[i + 1], ys[j + 1]));
                let uv = Rect::from_min_max(Pos2::new(us[i], vs[j]), Pos2::new(us[i + 1], vs[j + 1]));
                m.add_rect_with_uv(q, uv, c);
            }
        }
        self.p.add(m);
    }

    pub fn font(&self, pt: f32, face: Face) -> FontId {
        let bold = BOLD.load(std::sync::atomic::Ordering::Relaxed);
        let fam = if self.art.segoe {
            FontFamily::Name(match face {
                Face::Light => "light".into(),
                Face::Bold if bold => "bold".into(),
                _ => "regular".into(),
            })
        } else {
            FontFamily::Proportional
        };
        FontId::new(pt * PT * self.s, fam)
    }

    /// `text` laid out at `pt` rounded to whole pixels, and the scale that takes it to `pt` exactly. egui rasterizes every glyph again
    /// for every size it meets, so text that grows with a tile, or with a screen moving toward the viewer, would fill the glyph atlas
    /// with a new size each frame (and have it cleared and filled again); this way it meets a few whole-pixel sizes and the last fraction
    /// is a scale of the laid-out text.
    fn galley(&self, text: &str, pt: f32, face: Face) -> (std::sync::Arc<egui::Galley>, f32) {
        let mut font = self.font(pt, face);
        let ppp = self.ctx.pixels_per_point();
        let want = font.size;
        font.size = ((want * ppp).round().max(1.0)) / ppp;
        let k = want / font.size;
        (self.p.layout_no_wrap(text.to_string(), font, Color32::PLACEHOLDER), k)
    }

    /// Text whose drawn shape (not its line box) is centred down on `cy`, so that digits and letters line up with icons centred there
    /// whatever the font's ascent and descent. Across: its drawn shape centred on `x` (`h` Center: a letter in a ring), or its line ending
    /// at `x` (End) or starting there (Start). -> its width in units.
    #[allow(clippy::too_many_arguments)]
    pub fn text_mid(&self, text: &str, x: f32, cy: f32, pt: f32, face: Face, c: Rgba, h: Al, alpha: f32) -> f32 {
        if alpha <= 0.0 || text.is_empty() {
            return 0.0;
        }
        let (galley, k) = self.galley(text, pt, face);
        let ink = galley
            .rows
            .iter()
            .take(1)
            .flat_map(|r| r.row.glyphs.iter().map(move |g| (r.pos, g)))
            .filter(|(_, g)| !g.uv_rect.is_nothing())
            .map(|(at, g)| egui::Rect::from_min_size(at + (g.pos + g.uv_rect.offset).to_vec2(), g.uv_rect.size))
            .reduce(|a, b| a.union(b))
            .unwrap_or(egui::Rect::from_min_size(Pos2::ZERO, galley.size()));
        let across = match h {
            Al::Center => ink.center().x,
            Al::Start => 0.0,
            Al::End => galley.size().x,
        };
        let at = self.pos(x, cy) - Vec2::new(across, ink.center().y) * k;
        let mut shape = egui::epaint::TextShape::new(at, galley.clone(), colour(c, alpha));
        if k != 1.0 {
            shape.transform(egui::emath::TSTransform::new(at.to_vec2() * (1.0 - k), k));
        }
        self.p.add(shape);
        galley.size().x * k / self.s
    }

    /// Width of `text` in design units.
    pub fn measure(&self, text: &str, pt: f32, face: Face) -> f32 {
        let (g, k) = self.galley(text, pt, face);
        g.size().x * k / self.s
    }

    /// Text aligned in a box, with XUI's drop shadow (one 720p pixel right and down) when `shadow` has alpha. Returns its width in units.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&self, text: &str, a: R, pt: f32, face: Face, c: Rgba, shadow: Rgba, h: Al, v: Al, alpha: f32) -> f32 {
        if alpha <= 0.0 || text.is_empty() {
            return 0.0;
        }
        let x = match h {
            Al::Start => a.x,
            Al::Center => a.x + a.w / 2.0,
            Al::End => a.x + a.w,
        };
        let y = match v {
            Al::Start => a.y,
            Al::Center => a.y + a.h / 2.0,
            Al::End => a.y + a.h,
        };
        let align = Align2([
            match h {
                Al::Start => egui::Align::Min,
                Al::Center => egui::Align::Center,
                Al::End => egui::Align::Max,
            },
            match v {
                Al::Start => egui::Align::Min,
                Al::Center => egui::Align::Center,
                Al::End => egui::Align::Max,
            },
        ]);
        let (galley, k) = self.galley(text, pt, face);
        let rect = align.anchor_size(self.pos(x, y), galley.size() * k);
        let place = |at: Pos2, c: Color32| {
            let mut shape = egui::epaint::TextShape::new(at, galley.clone(), c);
            if k != 1.0 {
                shape.transform(egui::emath::TSTransform::new(at.to_vec2() * (1.0 - k), k));
            }
            self.p.add(shape);
        };
        if shadow[3] > 0 {
            place(rect.min + Vec2::splat(self.s), colour(shadow, alpha));
        }
        place(rect.min, colour(c, alpha));
        rect.width() / self.s
    }
}

/// The error function (Abramowitz and Stegun 7.1.26, within 1.5e-7).
fn erf(x: f32) -> f32 {
    let t = 1.0 / (1.0 + 0.3275911 * x.abs());
    let y = 1.0 - (((((1.061_405_4 * t - 1.453_152_1) * t) + 1.421_413_8) * t - 0.284_496_74) * t + 0.254_829_6) * t * (-x * x).exp();
    y.copysign(x)
}

/// XUI timelines run at 60 frames a second.
pub const FPS: f32 = 60.0;

#[cfg(test)]
mod tests {
    use super::*;

    /// The livery of the week is a car on nothing: the aurora goes behind it in the car's red; a photo that fills its frame gets none.
    #[test]
    fn a_cut_out_gives_its_paint_colour_and_a_full_picture_none() {
        let mut car = image::RgbaImage::from_pixel(200, 100, image::Rgba([0, 0, 0, 0]));
        for y in 30..80 {
            for x in 20..180 {
                // red paint, with silver and dark glass on it
                let px = if x < 60 {
                    [190, 190, 195, 255]
                } else if y < 45 {
                    [20, 20, 25, 255]
                } else {
                    [150, 28, 27, 255]
                };
                car.put_pixel(x, y, image::Rgba(px));
            }
        }
        assert_eq!(cutout_colour(&car), Some(rgb(150, 28, 27)));
        let photo = image::RgbaImage::from_pixel(200, 100, image::Rgba([150, 28, 27, 255]));
        assert_eq!(cutout_colour(&photo), None);
        let grey = image::RgbaImage::from_fn(200, 100, |x, _| image::Rgba([128, 128, 128, if x < 100 { 0 } else { 255 }]));
        assert_eq!(cutout_colour(&grey), Some(rgb(110, 130, 190)), "no strong hue: the default");
    }

    #[test]
    fn an_icon_finds_its_larger_drawing_by_file_name() {
        assert_eq!(larger("ico_64x_controller.png"), Some("ico_96x_controller.png"));
        assert_eq!(larger("ico_32x_Folder.png"), Some("ico_96x_folder.png"));
        assert_eq!(larger("dash/ico_32x_PC.png"), Some("ico_96x_PC.png"));
        // a different picture at 64 px: kept as it is
        assert_eq!(larger("ico_32x_network.png"), None);
        assert_eq!(larger("ico_96x_controller.png"), None);
        // every larger drawing is a bigger file of the 360's naming
        for (small, big) in LARGER {
            let size = |n: &str| n[4..n.find("x_").unwrap()].parse::<u32>().unwrap();
            assert!(size(big) > size(small), "{small} -> {big}");
            assert_eq!(*small, small.to_ascii_lowercase());
        }
    }

    #[test]
    fn a_flat_icon_finds_its_crisp_copy_in_its_own_module() {
        let files = [
            "pictures/dash/ico_64x_News.png",
            "pictures/hd/dash/ico_64x_News.png",
            "pictures/xam/ico_32x_Badge.png",
            "pictures/xam/ico_64x_News.png",
        ];
        let pack = Pack {
            dir: std::path::PathBuf::new(),
            files: files.iter().map(|f| (f.to_string(), (0, String::new()))).collect(),
        };
        let art = Art::new(Some(pack), false);
        assert_eq!(art.hd("ico_64x_news.png").as_deref(), Some("hd/dash/ico_64x_News.png"));
        assert_eq!(art.hd("dash/ico_64x_News.png").as_deref(), Some("hd/dash/ico_64x_News.png"));
        // xam's own file of that name has no copy; nor has a picture in more than one colour
        assert_eq!(art.hd("xam/ico_64x_News.png"), None);
        assert_eq!(art.hd("ico_32x_Badge.png"), None);
        assert_eq!(Art::new(None, false).hd("ico_64x_News.png"), None);
    }

    #[test]
    fn gradient_stops_hold_their_ends() {
        let s = [(0.0, rgb(0, 0, 0)), (0.5, rgb(100, 100, 100)), (1.0, rgb(200, 200, 200))];
        assert_eq!(at(&s, -1.0), rgb(0, 0, 0));
        assert_eq!(at(&s, 0.25), rgb(50, 50, 50));
        assert_eq!(at(&s, 0.75), rgb(150, 150, 150));
        assert_eq!(at(&s, 2.0), rgb(200, 200, 200));
    }

    #[test]
    fn a_blurred_edge_is_half_covered_and_erf_is_odd() {
        assert!(erf(0.0).abs() < 1e-6);
        assert!((erf(1.0) - 0.842_700_8).abs() < 1e-5);
        assert!((erf(-2.0) + 0.995_322_3).abs() < 1e-5);
        assert!((erf(5.0) - 1.0).abs() < 1e-6);
    }

    /// The hub panel (639 x 397) cutting the 1920 x 1080 splashes: the Motorsport logos measured on the files, Forza Motorsport 6's from
    /// x 70 and 5's to x 1855, stay inside what is shown.
    #[test]
    fn a_panel_keeps_the_motorsport_logos_whole() {
        let (pic, panel) = ([1920.0, 1080.0], [639.0, 397.0]);
        let shown = |art: &str| {
            let [u0, _, u1, _] = cover_uv(pic, panel, crate::games::splash_x(art));
            (u0 * 1920.0, u1 * 1920.0)
        };
        let (fm6_left, _) = shown("art:splash-fm6");
        assert!(
            fm6_left <= 70.0,
            "Forza Motorsport 6's logo starts at x 70; the panel shows from x {fm6_left}"
        );
        let (_, fm5_right) = shown("art:splash-fm5");
        assert!(
            fm5_right >= 1855.0,
            "Forza Motorsport 5's logo ends at x 1855; the panel shows to x {fm5_right}"
        );
        // the shape is kept: the full height and (639/397) / (1920/1080) = 90.5 % of the width
        let [u0, v0, u1, v1] = cover_uv(pic, panel, 0.5);
        assert_eq!((v0, v1), (0.0, 1.0));
        assert!(((u1 - u0) - (639.0 / 397.0) / (1920.0 / 1080.0)).abs() < 1e-4, "width shown {}", u1 - u0);
    }
}
