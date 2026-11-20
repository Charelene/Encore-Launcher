//! What avd ran texconv (Microsoft DirectXTex) for: a full mip chain from RGBA8 and its BC encoding. Mips are a 2x2
//! box filter, sRGB texels averaged in linear light (texconv's choice for an _SRGB source: DirectXTex's box filter
//! with sRGB in and out, rounded to nearest); BC4, BC5 and BC7 are encoded with block_compression (Nils
//! Hasenbanck, MIT: a Rust port of Intel's ISPC Texture Compressor kernels, MIT), on every core. Blocks past the
//! edge of a mip smaller than 4 pixels repeat its edge texels.
//!
//! BC7 uses block_compression's alpha_fast profile, which keeps FH2's constant AO alpha as exact as texconv's
//! (alpha_basic and alpha_slow gain RGB but leave it off by one level in up to two thirds of texels, and take 1.7x
//! and 5x as long); the head (1024 px) takes each block from the closer of alpha_fast and alpha_basic (alpha weighted
//! 4x), as alpha_fast alone left the face 2.4-3.7 dB behind texconv. Measured against the exact source pixels on
//! preset 00 and the dashboard avatar acc3150, mip 0, against avd's (texconv's GPU BC7; `fh2driver tex-quality`):
//! RGB 50.7-68.1 dB against texconv's 49.6-66.1, at least texconv's on every BC7 texture but one (preset 00's hair,
//! 54.19 against 54.24 dB); the AO alpha off by at most 3 levels against texconv's 5.

use block_compression::{BC7Settings, CompressionVariant};

use crate::swatch::{self, Texture};

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round_ties_even() as u8
}

/// The next mip down (each dimension halved, at least 1).
pub fn downsample(src: &[u8], w: usize, h: usize, srgb: bool) -> (Vec<u8>, usize, usize) {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let lut: Vec<f32> = (0..256)
        .map(|v| if srgb { srgb_to_linear(v as f32 / 255.0) } else { v as f32 / 255.0 })
        .collect();
    let mut out = vec![0u8; nw * nh * 4];
    for y in 0..nh {
        for x in 0..nw {
            let mut acc = [0f32; 4];
            let xs = [(2 * x).min(w - 1), (2 * x + 1).min(w - 1)];
            let ys = [(2 * y).min(h - 1), (2 * y + 1).min(h - 1)];
            for &sy in &ys {
                for &sx in &xs {
                    let p = &src[(sy * w + sx) * 4..(sy * w + sx) * 4 + 4];
                    for c in 0..3 {
                        acc[c] += lut[p[c] as usize];
                    }
                    acc[3] += p[3] as f32 / 255.0;
                }
            }
            let o = &mut out[(y * nw + x) * 4..(y * nw + x) * 4 + 4];
            for c in 0..3 {
                let v = acc[c] * 0.25;
                o[c] = to_u8(if srgb { linear_to_srgb(v) } else { v });
            }
            o[3] = to_u8(acc[3] * 0.25);
        }
    }
    (out, nw, nh)
}

/// The full mip chain of an RGBA8 image (mip 0 the image itself).
pub fn mip_chain(rgba: &[u8], w: usize, h: usize, srgb: bool) -> Vec<(Vec<u8>, usize, usize)> {
    let mut out = vec![(rgba.to_vec(), w, h)];
    while out.last().map(|m| m.1 > 1 || m.2 > 1).unwrap_or(false) {
        let (src, sw, sh) = out.last().unwrap();
        let next = downsample(src, *sw, *sh, srgb);
        out.push(next);
    }
    out
}

fn variant(fmt: u32) -> Result<CompressionVariant, String> {
    Ok(match fmt {
        swatch::BC7_SRGB | swatch::BC7_UNORM => CompressionVariant::BC7(BC7Settings::alpha_fast()),
        swatch::BC4_UNORM => CompressionVariant::BC4,
        swatch::BC5_UNORM => CompressionVariant::BC5,
        swatch::BC1_UNORM => CompressionVariant::BC1,
        f => return Err(format!("no encoder for format {f}")),
    })
}

/// `rgba` padded to whole 4x4 blocks by repeating its edge texels.
fn pad4(rgba: &[u8], w: usize, h: usize) -> (Vec<u8>, usize, usize) {
    let (pw, ph) = (w.div_ceil(4) * 4, h.div_ceil(4) * 4);
    if (pw, ph) == (w, h) {
        return (rgba.to_vec(), w, h);
    }
    let mut out = vec![0u8; pw * ph * 4];
    for y in 0..ph {
        for x in 0..pw {
            let s = (y.min(h - 1) * w + x.min(w - 1)) * 4;
            out[(y * pw + x) * 4..(y * pw + x) * 4 + 4].copy_from_slice(&rgba[s..s + 4]);
        }
    }
    (out, pw, ph)
}

/// One mip's blocks (`best`: BC7 blocks from the closer of alpha_fast and alpha_basic).
pub fn encode_mip(fmt: u32, rgba: &[u8], w: usize, h: usize, best: bool) -> Result<Vec<u8>, String> {
    if best && matches!(fmt, swatch::BC7_SRGB | swatch::BC7_UNORM) {
        return Ok(encode_bc7_best(rgba, w, h));
    }
    let v = variant(fmt)?;
    let bb = swatch::block_bytes(fmt).ok_or("not a block format")?;
    Ok(encode_with(v, bb, rgba, w, h))
}

/// Rows of blocks spread over the cores.
fn encode_with(v: CompressionVariant, bb: usize, rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let (src, pw, ph) = pad4(rgba, w, h);
    let rows = ph / 4;
    let row_bytes = (pw / 4) * bb;
    let mut out = vec![0u8; rows * row_bytes];
    let threads = crate::workers().min(rows.max(1));
    let per = rows.div_ceil(threads);
    std::thread::scope(|s| {
        for (k, chunk) in out.chunks_mut(per * row_bytes).enumerate() {
            let src = &src;
            s.spawn(move || {
                let r0 = k * per;
                let n = chunk.len() / row_bytes;
                let strip = &src[r0 * 4 * pw * 4..(r0 + n) * 4 * pw * 4];
                block_compression::encode::compress_rgba8(v, strip, chunk, pw as u32, (n * 4) as u32, (pw * 4) as u32);
            });
        }
    });
    out
}

/// FromRGBA in avd: RGBA8 (sRGB-encoded bytes for an sRGB format) to a BC mip chain.
pub fn from_rgba(rgba: &[u8], w: usize, h: usize, fmt: u32) -> Result<Texture, String> {
    let chain = mip_chain(rgba, w, h, swatch::is_srgb(fmt));
    // the head (1024 px, the face) takes the slower, closer encoding: alpha_fast alone leaves it 2-4 dB behind
    // texconv's GPU BC7, the two together 1.2 dB ahead
    let best = w * h > 512 * 512;
    let mut mips = Vec::with_capacity(chain.len());
    for (m, mw, mh) in &chain {
        mips.push(encode_mip(fmt, m, *mw, *mh, best)?);
    }
    Ok(Texture { fmt, w, h, mips })
}

/// One mip decoded to RGBA8 (as stored: an sRGB texture stays sRGB-encoded), for the checks.
pub fn decode(tex: &Texture, mip: usize) -> Result<Vec<u8>, String> {
    let (w, h) = swatch::mip_dims(tex.w, tex.h, tex.mips.len())[mip];
    let (pw, ph) = (w.div_ceil(4) * 4, h.div_ceil(4) * 4);
    let v = match tex.fmt {
        swatch::BC7_SRGB | swatch::BC7_UNORM => CompressionVariant::BC7(BC7Settings::alpha_basic()),
        swatch::BC4_UNORM => CompressionVariant::BC4,
        swatch::BC5_UNORM => CompressionVariant::BC5,
        swatch::BC1_UNORM => CompressionVariant::BC1,
        f => return Err(format!("no decoder for format {f}")),
    };
    let mut full = vec![0u8; pw * ph * 4];
    block_compression::decode::decompress_blocks_as_rgba8(v, pw as u32, ph as u32, &tex.mips[mip], &mut full);
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        out[y * w * 4..(y + 1) * w * 4].copy_from_slice(&full[y * pw * 4..y * pw * 4 + w * 4]);
    }
    Ok(out)
}

/// PSNR (dB) of two RGBA8 images over the channels in `mask` (r, g, b, a).
pub fn psnr(a: &[u8], b: &[u8], mask: [bool; 4]) -> f64 {
    let (mut se, mut n) = (0f64, 0usize);
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        if mask[i % 4] {
            let d = *x as f64 - *y as f64;
            se += d * d;
            n += 1;
        }
    }
    if se == 0.0 {
        return f64::INFINITY;
    }
    10.0 * (255.0f64 * 255.0 / (se / n as f64)).log10()
}

/// BC7 errors of one 4x4 block, alpha weighted 4 times (FH2's driver shaders read it as AO).
fn block_error(src: &[u8], dec: &[u8], stride: usize, bx: usize, by: usize) -> i64 {
    let mut e = 0i64;
    for y in 0..4 {
        for x in 0..4 {
            let i = ((by * 4 + y) * stride + bx * 4 + x) * 4;
            for c in 0..4 {
                let d = dec[i + c] as i64 - src[i + c] as i64;
                e += if c == 3 { 4 } else { 1 } * d * d;
            }
        }
    }
    e
}

/// BC7 for the largest textures (the head): every block with alpha_fast and with alpha_basic, the closer kept.
fn encode_bc7_best(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let (vf, vb) = (
        CompressionVariant::BC7(BC7Settings::alpha_fast()),
        CompressionVariant::BC7(BC7Settings::alpha_basic()),
    );
    let mut out = encode_with(vf, 16, rgba, w, h);
    let basic = encode_with(vb, 16, rgba, w, h);
    let (src, pw, ph) = pad4(rgba, w, h);
    let (mut df, mut db) = (vec![0u8; pw * ph * 4], vec![0u8; pw * ph * 4]);
    block_compression::decode::decompress_blocks_as_rgba8(vf, pw as u32, ph as u32, &out, &mut df);
    block_compression::decode::decompress_blocks_as_rgba8(vb, pw as u32, ph as u32, &basic, &mut db);
    let bw = pw / 4;
    for by in 0..ph / 4 {
        for bx in 0..bw {
            if block_error(&src, &db, pw, bx, by) < block_error(&src, &df, pw, bx, by) {
                let o = (by * bw + bx) * 16;
                out[o..o + 16].copy_from_slice(&basic[o..o + 16]);
            }
        }
    }
    out
}
