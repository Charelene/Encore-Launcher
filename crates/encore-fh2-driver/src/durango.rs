//! Durango (Xbox One) texture tiling for the swatchbins the build writes: XG_TILE_MODE_2D_THIN (14) textures,
//! whose small mips fall back to 1D_THIN (13), as Microsoft's xg.dll lays them out. A reimplementation, not a copy:
//! the layout was read off xg.dll on this PC (its XG_RESOURCE_LAYOUT per mip and GetTexelElementOffsetBytes for
//! every element, `xgcheck layout|map|bits`) and has the shape of a GCN macro-tiled surface as AMD's address
//! library describes it (addrlib, MIT; nothing of it is copied either):
//!
//!   - elements (pixels, or 4x4 blocks of a BC format) in 8x8 micro tiles, ordered x0 y0 x1 y1 x2 y2 (Morton);
//!   - 2D: macro tiles of 64 x 32 elements; byte address = the micro tile's low 256 bytes (pipe interleave), then
//!     3 pipe bits (P8_32x32_16x16: x3^y3^x4, x4^y4, x5^y5), 2 bank bits (x6^y4^y5, x7^y3; the y5 term is what
//!     xg.dll does, my reading of it as a per-macro-tile-row bank swizzle), then the rest of the micro tile and the
//!     macro tile's index (row-major) at 64 x bytes-per-element per pipe and bank;
//!   - 1D: micro tiles row-major, no swizzle;
//!   - mip 0 is 2D, padded to whole macro tiles; a later mip stays 2D while its pitch (mip 0's padded pitch >> mip)
//!     is at least 64 and its height at least 32 elements, else it is 1D with that pitch (at least 8) and its
//!     height padded to 8; the mips follow one another (2D ones aligned to a macro tile, 1D ones to 256 bytes).
//!
//! Proven byte-identical to xg.dll (CopyIntoSubresource and CopyFromSubresource) for every format and size the
//! build writes and a sweep of other power-of-two sizes and formats: `xgcheck compare`. Power-of-two sizes only.

use crate::swatch::{self, Texture};

#[derive(Clone, Copy, Debug)]
pub struct Level {
    pub offset: usize,
    pub size: usize,
    /// Elements per row and rows, padded.
    pub pitch: usize,
    pub height: usize,
    /// Nominal elements.
    pub w: usize,
    pub h: usize,
    pub macro_tiled: bool,
}

fn elem_bytes(fmt: u32) -> usize {
    swatch::block_bytes(fmt).unwrap_or(4)
}

fn elems(fmt: u32, px: usize) -> usize {
    if swatch::block_bytes(fmt).is_some() {
        px.div_ceil(4).max(1)
    } else {
        px.max(1)
    }
}

fn align(v: usize, a: usize) -> usize {
    v.div_ceil(a) * a
}

/// The mip layout of a 2D_THIN texture of `fmt`, `w` x `h` pixels with `mips` levels; and its total size.
pub fn layout(fmt: u32, w: usize, h: usize, mips: usize) -> Result<(Vec<Level>, usize), String> {
    if !w.is_power_of_two() || !h.is_power_of_two() {
        return Err(format!("{w}x{h}: Durango tiling here takes power-of-two sizes only"));
    }
    let bpe = elem_bytes(fmt);
    let macro_bytes = 64 * 32 * bpe;
    let p0 = align(elems(fmt, w), 64);
    let mut out = Vec::with_capacity(mips);
    let mut at = 0usize;
    for k in 0..mips {
        let (wk, hk) = (elems(fmt, (w >> k).max(1)), elems(fmt, (h >> k).max(1)));
        let pitch = (p0 >> k).max(1);
        let lvl = if k == 0 || (pitch >= 64 && hk >= 32) {
            let height = align(hk, 32);
            at = align(at, macro_bytes);
            Level {
                offset: at,
                size: pitch * height * bpe,
                pitch,
                height,
                w: wk,
                h: hk,
                macro_tiled: true,
            }
        } else {
            let pitch = pitch.max(8);
            let height = align(hk, 8);
            at = align(at, 256);
            Level {
                offset: at,
                size: pitch * height * bpe,
                pitch,
                height,
                w: wk,
                h: hk,
                macro_tiled: false,
            }
        };
        at = lvl.offset + lvl.size;
        out.push(lvl);
    }
    Ok((out, at))
}

fn morton(x: usize, y: usize) -> usize {
    (x & 1) | (y & 1) << 1 | (x & 2) << 1 | (y & 2) << 2 | (x & 4) << 2 | (y & 4) << 3
}

fn bit(v: usize, b: u32) -> usize {
    v >> b & 1
}

/// The byte offset of element (x, y) within a level.
pub fn element_offset(l: &Level, bpe: usize, x: usize, y: usize) -> usize {
    let pixel = morton(x & 7, y & 7) * bpe;
    if !l.macro_tiled {
        return ((y / 8) * (l.pitch / 8) + x / 8) * 64 * bpe + pixel;
    }
    let tile = (y / 32) * (l.pitch / 64) + x / 64;
    let total = tile * 64 * bpe + pixel;
    let pipe = (bit(x, 3) ^ bit(y, 3) ^ bit(x, 4)) | (bit(x, 4) ^ bit(y, 4)) << 1 | (bit(x, 5) ^ bit(y, 5)) << 2;
    let bank = (bit(x, 6) ^ bit(y, 4) ^ bit(y, 5)) | (bit(x, 7) ^ bit(y, 3)) << 1;
    (total & 0xff) | pipe << 8 | bank << 11 | (total >> 8) << 13
}

/// The tiled image of a linear mip chain (padding left zero, as xg.dll leaves a zeroed buffer).
pub fn tile(tex: &Texture, mode: u32) -> Result<Vec<u8>, String> {
    if mode != 14 {
        return Err(format!("tile mode {mode}: only 2D_THIN (14) is written"));
    }
    let bpe = elem_bytes(tex.fmt);
    let (levels, total) = layout(tex.fmt, tex.w, tex.h, tex.mips.len())?;
    let mut out = vec![0u8; total];
    for (l, src) in levels.iter().zip(&tex.mips) {
        if src.len() < l.w * l.h * bpe {
            return Err(format!("mip of {}x{} elements has {} bytes", l.w, l.h, src.len()));
        }
        for y in 0..l.h {
            for x in 0..l.w {
                let s = (y * l.w + x) * bpe;
                let d = l.offset + element_offset(l, bpe, x, y);
                out[d..d + bpe].copy_from_slice(&src[s..s + bpe]);
            }
        }
    }
    Ok(out)
}

/// The linear mip chain of a tiled image.
pub fn detile(data: &[u8], fmt: u32, w: usize, h: usize, mips: usize, mode: u32) -> Result<Texture, String> {
    if mode != 14 {
        return Err(format!("tile mode {mode}: only 2D_THIN (14) is read"));
    }
    let bpe = elem_bytes(fmt);
    let (levels, total) = layout(fmt, w, h, mips)?;
    if data.len() < total {
        return Err(format!("tiled data {} bytes, layout {total}", data.len()));
    }
    let mut out = Vec::with_capacity(mips);
    for l in &levels {
        let mut m = vec![0u8; l.w * l.h * bpe];
        for y in 0..l.h {
            for x in 0..l.w {
                let s = l.offset + element_offset(l, bpe, x, y);
                let d = (y * l.w + x) * bpe;
                m[d..d + bpe].copy_from_slice(&data[s..s + bpe]);
            }
        }
        out.push(m);
    }
    Ok(Texture { fmt, w, h, mips: out })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layouts_the_build_writes_have_xg_dll_sizes() {
        // XG_RESOURCE_LAYOUT.SizeBytes from xg.dll on this PC (xgcheck layout): BC7 sRGB 512 and 1024, BC4 and BC5 64
        for (fmt, w, mips, size) in [(99, 512, 10, 354304), (99, 1024, 11, 1402880), (80, 64, 7, 21504), (83, 64, 7, 43008)] {
            assert_eq!(layout(fmt, w, w, mips).unwrap().1, size, "fmt {fmt} {w}");
        }
        // and the stock textures' sizes (stighelmet 2048 BC7 and BC4)
        assert_eq!(layout(99, 2048, 2048, 12).unwrap().1, 5597184);
        assert_eq!(layout(80, 2048, 2048, 12).unwrap().1, 2798592);
    }

    #[test]
    fn tiling_round_trips() {
        let fmt = 99;
        let mips: Vec<Vec<u8>> = crate::swatch::mip_dims(256, 128, 9)
            .iter()
            .enumerate()
            .map(|(k, &(w, h))| (0..crate::swatch::mip_size(fmt, w, h)).map(|i| (i * 7 + k) as u8).collect())
            .collect();
        let t = Texture { fmt, w: 256, h: 128, mips };
        let back = detile(&tile(&t, 14).unwrap(), fmt, 256, 128, 9, 14).unwrap();
        assert_eq!(back.mips, t.mips);
    }

    #[test]
    fn other_sizes_are_refused() {
        assert!(layout(99, 300, 300, 1).is_err());
    }
}
