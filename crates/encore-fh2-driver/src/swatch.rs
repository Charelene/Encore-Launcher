//! Durango (Xbox One) swatchbins: TXCB 2.0 with a TXCH header (guid, u16 w, h, depth, full w, full h, unk, u8 mips,
//! full mips, base mip, u32 flags: tile mode 0-4, encoding 5-10, colour profile 20-22) and the GPU-tiled mip chain.
//! A port of avd/swatch.go (from FH2-BodyTypeTwo's gotool/swatch.go, the layout of its port/swatch.py), with the
//! tiling done by durango.rs instead of xg.dll and the encoding by texture.rs instead of texconv.

use crate::grub::{Blob, Bundle, Meta};

pub const BC1_UNORM: u32 = 71;
pub const BC4_UNORM: u32 = 80;
pub const BC5_UNORM: u32 = 83;
pub const BC7_UNORM: u32 = 98;
pub const BC7_SRGB: u32 = 99;
pub const RGBA8: u32 = 28;
pub const RGBA8_SRGB: u32 = 29;

const ENCODING: [[u32; 2]; 21] = [
    [71, 72],
    [74, 75],
    [77, 78],
    [80, 80],
    [81, 81],
    [83, 83],
    [84, 84],
    [95, 0],
    [96, 0],
    [98, 99],
    [2, 0],
    [11, 0],
    [10, 0],
    [28, 29],
    [85, 0],
    [86, 0],
    [0, 0],
    [0, 0],
    [0, 0],
    [61, 0],
    [65, 0],
];

/// Bytes per 4x4 block of a BC format, or None.
pub fn block_bytes(f: u32) -> Option<usize> {
    match f {
        71 | 72 | 80 | 81 => Some(8),
        74 | 75 | 77 | 78 | 83 | 84 | 95 | 96 | 98 | 99 => Some(16),
        _ => None,
    }
}

pub fn is_srgb(f: u32) -> bool {
    matches!(f, 29 | 72 | 75 | 78 | 99)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Txch {
    pub guid: [u8; 16],
    pub w: u16,
    pub h: u16,
    pub depth: u16,
    pub full_w: u16,
    pub full_h: u16,
    pub unk: u16,
    pub mips: u8,
    pub full_mips: u8,
    pub base_mip: u8,
    pub flags: u32,
}

impl Txch {
    pub fn parse(d: &[u8]) -> Result<Txch, String> {
        if d.len() < 35 {
            return Err("TXCH too short".into());
        }
        let u = |o: usize| u16::from_le_bytes([d[o], d[o + 1]]);
        let mut guid = [0u8; 16];
        guid.copy_from_slice(&d[..16]);
        Ok(Txch {
            guid,
            w: u(16),
            h: u(18),
            depth: u(20),
            full_w: u(22),
            full_h: u(24),
            unk: u(26),
            mips: d[28],
            full_mips: d[29],
            base_mip: d[30],
            flags: u32::from_le_bytes([d[31], d[32], d[33], d[34]]),
        })
    }

    pub fn pack(&self) -> Vec<u8> {
        let mut d = vec![0u8; 35];
        d[..16].copy_from_slice(&self.guid);
        for (o, v) in [
            (16, self.w),
            (18, self.h),
            (20, self.depth),
            (22, self.full_w),
            (24, self.full_h),
            (26, self.unk),
        ] {
            d[o..o + 2].copy_from_slice(&v.to_le_bytes());
        }
        d[28] = self.mips;
        d[29] = self.full_mips;
        d[30] = self.base_mip;
        d[31..35].copy_from_slice(&self.flags.to_le_bytes());
        d
    }

    pub fn tile_mode(&self) -> u32 {
        self.flags & 0x1f
    }
    pub fn srgb(&self) -> bool {
        (self.flags >> 20) & 7 != 0
    }
    pub fn fmt(&self) -> u32 {
        let e = ENCODING.get(((self.flags >> 5) & 0x3f) as usize).copied().unwrap_or([0, 0]);
        if self.srgb() && e[1] != 0 { e[1] } else { e[0] }
    }
}

pub fn mip_dims(w: usize, h: usize, mips: usize) -> Vec<(usize, usize)> {
    let (mut w, mut h) = (w, h);
    (0..mips)
        .map(|_| {
            let d = (w, h);
            w = (w / 2).max(1);
            h = (h / 2).max(1);
            d
        })
        .collect()
}

pub fn mip_size(f: u32, w: usize, h: usize) -> usize {
    match block_bytes(f) {
        Some(bb) => w.div_ceil(4).max(1) * h.div_ceil(4).max(1) * bb,
        None => w * h * 4,
    }
}

/// The TXCH header of a swatchbin.
pub fn header(raw: &[u8]) -> Result<Txch, String> {
    let bn = Bundle::parse(raw)?;
    let b = bn.first("TXCB").ok_or("no TXCB blob")?;
    Txch::parse(&b.get_meta("TXCH").ok_or("no TXCH")?.data)
}

/// A texture's linear mip chain (each mip its blocks or pixels, rows packed).
#[derive(Clone, Debug)]
pub struct Texture {
    pub fmt: u32,
    pub w: usize,
    pub h: usize,
    pub mips: Vec<Vec<u8>>,
}

/// An FH2 swatchbin of `tex` with the flags and guid of `template` (same format), tiled for Durango.
pub fn write(tex: &Texture, template: &Txch) -> Result<Vec<u8>, String> {
    let mut h = *template;
    if h.fmt() != tex.fmt {
        return Err(format!("format {} != template {}", tex.fmt, h.fmt()));
    }
    h.w = tex.w as u16;
    h.full_w = tex.w as u16;
    h.h = tex.h as u16;
    h.full_h = tex.h as u16;
    h.mips = tex.mips.len() as u8;
    h.full_mips = tex.mips.len() as u8;
    h.base_mip = 0;
    let data = crate::durango::tile(tex, h.tile_mode())?;
    let bn = Bundle {
        major: 1,
        minor: 0,
        align: 1,
        blobs: vec![Blob::new("TXCB", 2, 0, vec![Meta::new("TXCH", h.pack())], data)],
    };
    Ok(bn.serialize())
}

/// A swatchbin's header and linear mip chain.
pub fn read(raw: &[u8]) -> Result<(Txch, Texture), String> {
    let bn = Bundle::parse(raw)?;
    let b = bn.first("TXCB").ok_or("no TXCB blob")?;
    let h = Txch::parse(&b.get_meta("TXCH").ok_or("no TXCH")?.data)?;
    let tex = crate::durango::detile(&b.data, h.fmt(), h.w as usize, h.h as usize, h.mips as usize, h.tile_mode())?;
    Ok((h, tex))
}
