//! Crisp larger copies of the pack's icons (`pictures/hd/<module>/<file>`, SIZE px square). The 360 drew its icons for a 720p screen, so
//! a window above that stretches them soft; the dash draws these instead once an icon is shown bigger than its own file. Only icons in
//! one flat colour get one: the icon's alpha (its shape) is resampled with Catmull-Rom and its edge steepened back to about one pixel
//! wide, and its colour is kept as it is. Icons in more than one colour, or with see-through areas inside them rather than only at their
//! edges, are left out (the dash stretches the original for those).

use image::imageops::{self, FilterType};
use image::{ImageBuffer, Luma, Rgba, RgbaImage};

/// The copies' side: a 64-unit icon at three times 720p (a 4K window).
pub const SIZE: u32 = 192;

/// The icon's one colour, when it has one: every pixel that shows (alpha 64 and up) within 16 of the solid pixels' colour in each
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

/// The SIZE px copy of a square icon smaller than SIZE, when it is in one flat colour.
pub fn upscale(img: &RgbaImage) -> Option<RgbaImage> {
    let (w, h) = img.dimensions();
    if w != h || w >= SIZE {
        return None;
    }
    let rgb = flat(img)?;
    let alpha: ImageBuffer<Luma<f32>, Vec<f32>> = ImageBuffer::from_fn(w, h, |x, y| Luma([img.get_pixel(x, y)[3] as f32 / 255.0]));
    let big = imageops::resize(&alpha, SIZE, SIZE, FilterType::CatmullRom);
    // resampling spreads a one-pixel edge over `k` pixels; steepening it by `k` about half cover brings it back to one
    let k = SIZE as f32 / w as f32;
    Some(RgbaImage::from_fn(SIZE, SIZE, |x, y| {
        let a = ((big.get_pixel(x, y)[0] - 0.5) * k + 0.5).clamp(0.0, 1.0);
        Rgba([rgb[0], rgb[1], rgb[2], (a * 255.0).round() as u8])
    }))
}

/// The copy's PNG, compressed hard (they are flat shapes).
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

    /// A white disc of radius `r` in a `side` px square, anti-aliased by coverage.
    fn disc(side: u32, r: f32) -> RgbaImage {
        let c = side as f32 / 2.0;
        RgbaImage::from_fn(side, side, |x, y| {
            let d = ((x as f32 + 0.5 - c).powi(2) + (y as f32 + 0.5 - c).powi(2)).sqrt();
            Rgba([235, 235, 235, ((r - d + 0.5).clamp(0.0, 1.0) * 255.0) as u8])
        })
    }

    #[test]
    fn a_flat_icon_grows_with_its_colour_kept_and_a_sharp_edge() {
        let big = upscale(&disc(32, 10.0)).unwrap();
        assert_eq!(big.dimensions(), (SIZE, SIZE));
        assert!(big.pixels().all(|p| p[0] == 235 && p[1] == 235 && p[2] == 235));
        // across the edge at 6x: solid inside, clear outside, and at most two pixels between
        let row: Vec<u8> = (0..SIZE).map(|x| big.get_pixel(x, SIZE / 2)[3]).collect();
        assert_eq!(row[(SIZE / 2) as usize], 255);
        assert_eq!(row[0], 0);
        assert!(row.iter().filter(|a| (1..255).contains(*a)).count() <= 4, "{row:?}");
        // the disc keeps its size: radius 10 of 32 is 60 of 192
        let solid = row.iter().filter(|a| **a >= 128).count() as i32;
        assert!((solid - 120).abs() <= 2, "{solid}");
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
}
