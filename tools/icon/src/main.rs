//! `encore-icon <logo.svg> <out.ico>`: renders the SVG at every icon size Windows asks an exe for (16, 24, 32, 48, 64, 128, 256) and writes
//! them as one .ico. Each size is rendered from the vector paths, not scaled down from a large bitmap, so the small sizes stay sharp.
//! The 256 entry is stored as PNG and the smaller ones as 32-bit BMP (BITMAPINFOHEADER + XOR pixels + AND mask), the layout the ICO format
//! defines and every Windows version since Vista reads.

use std::process::ExitCode;

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Tree};

const SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

fn render(tree: &Tree, size: u32) -> Pixmap {
    let mut pixmap = Pixmap::new(size, size).expect("icon size is not zero");
    let svg = tree.size();
    let scale = Transform::from_scale(size as f32 / svg.width(), size as f32 / svg.height());
    resvg::render(tree, scale, &mut pixmap.as_mut());
    pixmap
}

/// A 32-bit BMP icon entry: the header with double height (XOR + AND masks), the pixels bottom-up as BGRA with straight alpha, then the
/// 1-bit AND mask (rows padded to 32 bits; set where the pixel is fully transparent).
fn bmp_entry(pixmap: &Pixmap) -> Vec<u8> {
    let (w, h) = (pixmap.width(), pixmap.height());
    let mut out = Vec::new();
    out.extend_from_slice(&40u32.to_le_bytes()); // biSize
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&((h * 2) as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bit count
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    let mask_row = w.div_ceil(32) * 4;
    out.extend_from_slice(&(w * h * 4 + mask_row * h).to_le_bytes()); // image size
    out.extend_from_slice(&[0u8; 16]); // resolution, colours used, important colours
    let px = pixmap.pixels();
    for y in (0..h).rev() {
        for x in 0..w {
            let c = px[(y * w + x) as usize].demultiply();
            out.extend_from_slice(&[c.blue(), c.green(), c.red(), c.alpha()]);
        }
    }
    for y in (0..h).rev() {
        let mut row = vec![0u8; mask_row as usize];
        for x in 0..w {
            if px[(y * w + x) as usize].alpha() == 0 {
                row[(x / 8) as usize] |= 0x80 >> (x % 8);
            }
        }
        out.extend_from_slice(&row);
    }
    out
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [svg, ico] = args.as_slice() else {
        eprintln!("usage: encore-icon <logo.svg> <out.ico>");
        return ExitCode::FAILURE;
    };
    let data = match std::fs::read(svg) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{svg}: {e}");
            return ExitCode::FAILURE;
        }
    };
    let tree = match Tree::from_data(&data, &Options::default()) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{svg}: {e}");
            return ExitCode::FAILURE;
        }
    };
    let mut entries = Vec::new();
    for size in SIZES {
        let pixmap = render(&tree, size);
        let bytes = if size >= 256 {
            pixmap.encode_png().expect("PNG encoding of a pixmap")
        } else {
            bmp_entry(&pixmap)
        };
        entries.push((size, bytes));
    }
    // ICONDIR, one ICONDIRENTRY per size (width/height 0 means 256), then the images
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // type: icon
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * entries.len() as u32;
    for (size, bytes) in &entries {
        let dim = if *size >= 256 { 0 } else { *size as u8 };
        out.extend_from_slice(&[dim, dim, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bit count
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += bytes.len() as u32;
    }
    for (_, bytes) in &entries {
        out.extend_from_slice(bytes);
    }
    if let Err(e) = std::fs::write(ico, &out) {
        eprintln!("{ico}: {e}");
        return ExitCode::FAILURE;
    }
    println!("{ico}: {} sizes, {} bytes", entries.len(), out.len());
    ExitCode::SUCCESS
}
