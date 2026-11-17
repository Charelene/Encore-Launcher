//! Crisp larger pictures made from the dashboard's own, SIZE px square: copies of the pack's icons (`pictures/hd/<module>/<file>`), which
//! the dash draws once an icon is shown bigger than its own file (the 360 drew them for a 720p screen), and pictures made for Encore
//! from another module's (`pictures/encore/<name>`, pack.rs MADE). Only pictures in one flat colour are made: the shape (alpha) is
//! softened by a fraction of a pixel, resampled with Catmull-Rom and its edge steepened back to under two pixels, and the colour is kept
//! as it is. The softening keeps one-pixel lines (the globe of ico_64x_xboxlive) even and their curves smooth; steepening without it
//! cuts them into steps. Pictures in more than one colour, or with see-through areas inside them rather than only at their edges, are
//! left out (the dash stretches the original for those).

use image::imageops::{self, FilterType};
use image::{ImageBuffer, Luma, Rgba, RgbaImage};

/// The pictures' side: a 64-unit icon at three times 720p (a 4K window).
pub const SIZE: u32 = 192;
/// Softening before the resample, in the source's pixels.
const SOFTEN: f32 = 0.45;
/// How much of the resample's spread the edge is steepened by (1 would bring it back to one pixel; less keeps thin lines whole).
const STEEPEN: f32 = 0.6;
/// The cover the steepened edge passes through: a little under half, as the softening lowers a thin line's peak.
const CUT: f32 = 0.45;
/// How much of its square a made picture's shape fills: as the dash's own 64 px tile icons do (ActivityFeed 0.91, controller and
/// StartParty 0.94, Marketplace 0.97).
const FILL: f32 = 0.94;

type Alpha = ImageBuffer<Luma<f32>, Vec<f32>>;

/// The picture's one colour, when it has one: every pixel that shows (alpha 64 and up) within 16 of the solid pixels' colour in each
/// channel, and no partly see-through pixel with partly see-through pixels all round it (a translucent area, not an anti-aliased edge).
fn flat(img: &RgbaImage) -> Option<[u8; 3]> {
    let (w, h) = img.dimensions();
    let solid: Vec<&Rgba<u8>> = img.pixels().filter(|p| p[3] >= 224).collect();
    if solid.is_empty() {
        return None;
    }
    let mean = |c: usize| (solid.iter().map(|p| p[c] as u32).sum::<u32>() / solid.len() as u32) as u8;
    let rgb = [mean(0), mean(1), mean(2)];
    if img.pixels().any(|p| p[3] >= 64 && (0..3).any(|c| p[c].abs_diff(rgb[c]) > 16)) {
        return None;
    }
    let partial = |x: i64, y: i64| x >= 0 && y >= 0 && x < w as i64 && y < h as i64 && (48..=207).contains(&img.get_pixel(x as u32, y as u32)[3]);
    for y in 0..h as i64 {
        for x in 0..w as i64 {
            if partial(x, y) && (-1..=1).all(|dy| (-1..=1).all(|dx| partial(x + dx, y + dy))) {
                return None;
            }
        }
    }
    Some(rgb)
}

fn alpha(img: &RgbaImage) -> Alpha {
    ImageBuffer::from_fn(img.width(), img.height(), |x, y| Luma([img.get_pixel(x, y)[3] as f32 / 255.0]))
}

/// A square shape `a` drawn SIZE px in `rgb` (see the module's note).
fn crisp(a: &Alpha, rgb: [u8; 3]) -> RgbaImage {
    let big = imageops::resize(&imageops::blur(a, SOFTEN), SIZE, SIZE, FilterType::CatmullRom);
    let gain = STEEPEN * SIZE as f32 / a.width() as f32;
    RgbaImage::from_fn(SIZE, SIZE, |x, y| {
        let v = ((big.get_pixel(x, y)[0] - CUT) * gain + 0.5).clamp(0.0, 1.0);
        Rgba([rgb[0], rgb[1], rgb[2], (v * 255.0).round() as u8])
    })
}

/// The SIZE px copy of a square icon smaller than SIZE, when it is in one flat colour.
pub fn upscale(img: &RgbaImage) -> Option<RgbaImage> {
    let (w, h) = img.dimensions();
    if w != h || w >= SIZE {
        return None;
    }
    Some(crisp(&alpha(img), flat(img)?))
}

/// A flat icon drawn inside a ring (Zune's ico_64x_xbox_music_news) without the ring, its shape filling the square as the dash's tile
/// icons do, SIZE px. The ring is the outermost band around the middle that something shows in; it ends where a band all round is
/// empty, and everything from there out goes.
pub fn without_ring(img: &RgbaImage) -> Result<RgbaImage, String> {
    let rgb = flat(img).ok_or("not one flat colour")?;
    let mut a = alpha(img);
    let (w, h) = a.dimensions();
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let dist = |x: u32, y: u32| ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
    // the most any pixel shows in each half-pixel band out from the middle (near it, some bands hold no pixel at all)
    let mut band: Vec<Option<f32>> = vec![None; (dist(0, 0) * 2.0) as usize + 2];
    for (x, y, p) in a.enumerate_pixels() {
        let b = &mut band[(dist(x, y) * 2.0) as usize];
        *b = Some(b.unwrap_or(0.0).max(p[0]));
    }
    let shows = |m: &Option<f32>| m.is_some_and(|v| v >= 0.5);
    let ring = band.iter().rposition(shows).ok_or("nothing shows")?;
    let gap = band[..ring]
        .iter()
        .rposition(|m| m.is_some_and(|v| v < 0.05))
        .ok_or("no gap inside the ring")?;
    if !band[..gap].iter().any(shows) {
        return Err("nothing inside the ring".into());
    }
    let cut = gap as f32 / 2.0;
    for (x, y, p) in a.enumerate_pixels_mut() {
        if dist(x, y) >= cut {
            p[0] = 0.0;
        }
    }
    Ok(crisp(&framed(&a), rgb))
}

/// The shape in `a` centred in a square it fills FILL of, its size taken where it shows at a quarter or more (as the FILL figures were
/// measured); its fainter edge pixels come along.
fn framed(a: &Alpha) -> Alpha {
    let shows: Vec<(u32, u32)> = a.enumerate_pixels().filter(|(_, _, p)| p[0] >= 0.25).map(|(x, y, _)| (x, y)).collect();
    let x0 = shows.iter().map(|p| p.0).min().unwrap_or(0) as i64;
    let x1 = shows.iter().map(|p| p.0).max().unwrap_or(0) as i64;
    let y0 = shows.iter().map(|p| p.1).min().unwrap_or(0) as i64;
    let y1 = shows.iter().map(|p| p.1).max().unwrap_or(0) as i64;
    let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
    let mut n = (bw.max(bh) as f32 / FILL).ceil() as i64;
    if (n - bw.max(bh)) % 2 == 1 {
        n += 1; // the longer side centred on whole pixels
    }
    let (ox, oy) = (x0 - (n - bw) / 2, y0 - (n - bh) / 2);
    ImageBuffer::from_fn(n as u32, n as u32, |x, y| {
        let (sx, sy) = (x as i64 + ox, y as i64 + oy);
        let inside = sx >= 0 && sy >= 0 && sx < a.width() as i64 && sy < a.height() as i64;
        Luma([if inside { a.get_pixel(sx as u32, sy as u32)[0] } else { 0.0 }])
    })
}

/// The picture's PNG, compressed hard (they are flat shapes).
pub fn png(img: &RgbaImage) -> Vec<u8> {
    use image::ImageEncoder;
    use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Best, PngFilter::Adaptive)
        .write_image(img.as_raw(), img.width(), img.height(), image::ExtendedColorType::Rgba8)
        .expect("a PNG encodes into memory");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// White (235) where `inside(distance from the middle)` holds, anti-aliased by a pixel, in a `side` px square.
    fn shape(side: u32, cover: impl Fn(f32) -> f32) -> RgbaImage {
        let c = side as f32 / 2.0;
        RgbaImage::from_fn(side, side, |x, y| {
            let d = ((x as f32 + 0.5 - c).powi(2) + (y as f32 + 0.5 - c).powi(2)).sqrt();
            Rgba([235, 235, 235, (cover(d).clamp(0.0, 1.0) * 255.0) as u8])
        })
    }

    fn disc(side: u32, r: f32) -> RgbaImage {
        shape(side, |d| r - d + 0.5)
    }

    /// The alpha across the middle row.
    fn row(img: &RgbaImage) -> Vec<u8> {
        (0..img.width()).map(|x| img.get_pixel(x, img.height() / 2)[3]).collect()
    }

    #[test]
    fn a_flat_icon_grows_with_its_colour_kept_and_a_sharp_edge() {
        let big = upscale(&disc(32, 10.0)).unwrap();
        assert_eq!(big.dimensions(), (SIZE, SIZE));
        assert!(big.pixels().all(|p| p[0] == 235 && p[1] == 235 && p[2] == 235));
        // across the edge at 6x: solid inside, clear outside, and at most four pixels between at each edge (two of them at 1440p,
        // where a 32-unit icon is drawn a third of this size)
        let row = row(&big);
        assert_eq!(row[(SIZE / 2) as usize], 255);
        assert_eq!(row[0], 0);
        assert!(row.iter().filter(|a| (1..255).contains(*a)).count() <= 8, "{row:?}");
        // the disc keeps its size: radius 10 of 32 is 60 of 192
        let solid = row.iter().filter(|a| **a >= 128).count() as i32;
        assert!((solid - 120).abs() <= 2, "{solid}");
    }

    /// A one-pixel line keeps its width all along: steepening without softening made it come and go with the pixel grid.
    #[test]
    fn a_thin_diagonal_line_stays_even() {
        let line = RgbaImage::from_fn(64, 64, |x, y| {
            let d = (x as f32 - y as f32 * 0.37 - 10.0).abs(); // a steep line, one pixel wide
            Rgba([235, 235, 235, ((1.0 - d).clamp(0.0, 1.0) * 255.0) as u8])
        });
        let big = upscale(&line).unwrap();
        let widths: Vec<usize> = (40..150).map(|y| (0..SIZE).filter(|x| big.get_pixel(*x, y)[3] >= 128).count()).collect();
        let (lo, hi) = (widths.iter().min().unwrap(), widths.iter().max().unwrap());
        assert!(*lo >= 2 && hi - lo <= 1, "{widths:?}");
    }

    #[test]
    fn coloured_or_translucent_icons_are_left_out() {
        let mut two = disc(32, 10.0);
        two.put_pixel(16, 16, Rgba([255, 0, 0, 255]));
        assert!(upscale(&two).is_none());
        let glass = RgbaImage::from_fn(32, 32, |x, _| Rgba([255, 255, 255, if x < 4 { 255 } else { 128 }]));
        assert!(upscale(&glass).is_none());
        assert!(upscale(&disc(SIZE, 40.0)).is_none(), "already as big");
    }

    #[test]
    fn a_ring_goes_and_what_it_held_fills_the_square() {
        // a disc of radius 8 inside a ring from 26 to 30
        let ringed = shape(64, |d| (8.5 - d).max((d - 25.5).min(30.5 - d)));
        let made = without_ring(&ringed).unwrap();
        assert_eq!(made.dimensions(), (SIZE, SIZE));
        let row = row(&made);
        // the disc is 17 px across: in a 19 px square that is 0.89 of it, the closest to FILL whole pixels allow
        let solid = row.iter().filter(|a| **a >= 128).count() as f32 / SIZE as f32;
        assert!((0.85..=FILL + 0.01).contains(&solid), "{solid}");
        assert_eq!(row[2], 0, "nothing of the ring is left");
        assert_eq!(row[(SIZE / 2) as usize], 255);
        assert!(without_ring(&disc(64, 20.0)).is_err(), "no ring to take off");
    }
}
