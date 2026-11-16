//! Account pictures (launcher/fh2mp_launcher/ui/images.py): any common format in, the largest centred square scaled to a size, PNG out.

use image::{DynamicImage, ImageFormat, imageops::FilterType};

/// The centred square of `raw` at `size` x `size` as PNG: RGBA when `rgba`, else RGB. None when it cannot be read.
pub fn square_png(raw: &[u8], size: u32, rgba: bool) -> Option<Vec<u8>> {
    let img = image::load_from_memory(raw).ok()?;
    square(&img, size, rgba)
}

pub fn square(img: &DynamicImage, size: u32, rgba: bool) -> Option<Vec<u8>> {
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return None;
    }
    let side = w.min(h);
    let cropped = img
        .crop_imm((w - side) / 2, (h - side) / 2, side, side)
        .resize_exact(size, size, FilterType::CatmullRom);
    let out = if rgba {
        DynamicImage::ImageRgba8(cropped.to_rgba8())
    } else {
        DynamicImage::ImageRgb8(cropped.to_rgb8())
    };
    let mut buf = std::io::Cursor::new(Vec::new());
    out.write_to(&mut buf, ImageFormat::Png).ok()?;
    Some(buf.into_inner())
}

/// A picture the player picked -> (256x256 RGBA PNG for the server, 1080x1080 RGB PNG for an older Azimuth's Gamerpic.png).
pub fn prepare(raw: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let img = image::load_from_memory(raw).ok()?;
    Some((square(&img, 256, true)?, square(&img, 1080, false)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_picture_becomes_its_centred_square() {
        let mut img = image::RgbaImage::from_pixel(300, 100, image::Rgba([255, 0, 0, 255]));
        for y in 0..100 {
            for x in 100..200 {
                img.put_pixel(x, y, image::Rgba([0, 0, 255, 255]));
            }
        }
        let mut raw = std::io::Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(img).write_to(&mut raw, ImageFormat::Png).unwrap();
        let out = image::load_from_memory(&square_png(raw.get_ref(), 256, true).unwrap()).unwrap();
        assert_eq!((out.width(), out.height(), out.color()), (256, 256, image::ColorType::Rgba8));
        assert_eq!(out.to_rgba8().get_pixel(128, 128).0, [0, 0, 255, 255], "the middle third is what stays");
        let (small, big) = prepare(raw.get_ref()).unwrap();
        assert_eq!(image::load_from_memory(&big).unwrap().color(), image::ColorType::Rgb8);
        assert_eq!(image::load_from_memory(&small).unwrap().width(), 256);
        assert!(square_png(b"not a picture", 256, true).is_none());
    }
}
