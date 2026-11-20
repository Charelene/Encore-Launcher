//! Avatar textures: the records that follow a mesh's sub-meshes (and the face textures of block 2).
//!
//! Record, as XAM 2.0.17559 reads it (0x81978680; the 8-byte prefix in the mesh loop 0x81974a90):
//!   prefix  offset 32, size 32       where the texture goes in the mesh's GPU region
//!   0x21 bytes of bitfields:
//!     0x00 32  D3D format (bit 8 = tiled; low 6 bits the GPU texture format)
//!     0x20 32  width      0x40 32 height
//!     0x60 32  size       0x80 32 slice size     0xA0 32 slice count
//!     0xC0  1  empty: no data follows, the memory is zeroed
//!     0xC1  1  linear: rows are stored untiled and XAM tiles them (through a function the title hands it);
//!              when clear, the rows are already in the GPU's tiled order
//!     0xC2 32  bytes per row       0xE2 32 rows (per slice)
//!   then slice count x rows x row bytes of data.

use crate::mesh::Bits;

#[derive(Debug, Clone)]
pub struct Texture {
    pub offset: u32,
    pub size_prefix: u32,
    pub format: u32,
    pub width: u32,
    pub height: u32,
    pub size: u32,
    pub slice_size: u32,
    pub slices: u32,
    pub empty: bool,
    pub linear: bool,
    pub row_bytes: u32,
    pub rows: u32,
    /// slices x rows x row_bytes, as stored.
    pub data: Vec<u8>,
}

fn rgb565(c: u16) -> [u8; 3] {
    let r = ((c >> 11) & 31) as u32;
    let g = ((c >> 5) & 63) as u32;
    let b = (c & 31) as u32;
    [((r * 255 + 15) / 31) as u8, ((g * 255 + 31) / 63) as u8, ((b * 255 + 15) / 31) as u8]
}

/// One DXT colour block (8 bytes, little-endian words) into 16 RGBA pixels.
fn color_block(b: &[u8], four: bool, out: &mut [[u8; 4]; 16]) {
    let c0 = u16::from_le_bytes([b[0], b[1]]);
    let c1 = u16::from_le_bytes([b[2], b[3]]);
    let (p0, p1) = (rgb565(c0), rgb565(c1));
    let mut pal = [[p0[0], p0[1], p0[2], 255], [p1[0], p1[1], p1[2], 255], [0; 4], [0; 4]];
    let mix = |a: u8, b: u8, wa: u32, wb: u32| ((a as u32 * wa + b as u32 * wb) / (wa + wb)) as u8;
    if four || c0 > c1 {
        for k in 0..3 {
            pal[2][k] = mix(p0[k], p1[k], 2, 1);
            pal[3][k] = mix(p0[k], p1[k], 1, 2);
        }
        pal[2][3] = 255;
        pal[3][3] = 255;
    } else {
        for k in 0..3 {
            pal[2][k] = mix(p0[k], p1[k], 1, 1);
        }
        pal[2][3] = 255;
        pal[3] = [0, 0, 0, 0];
    }
    let idx = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
    for (i, px) in out.iter_mut().enumerate() {
        *px = pal[((idx >> (2 * i)) & 3) as usize];
    }
}

/// DXT5 interpolated alpha (8 bytes) into the alpha of 16 pixels.
fn alpha_block(b: &[u8], out: &mut [[u8; 4]; 16]) {
    let (a0, a1) = (b[0] as u32, b[1] as u32);
    let mut pal = [a0, a1, 0, 0, 0, 0, 0, 0];
    if a0 > a1 {
        for i in 1..7 {
            pal[i + 1] = ((7 - i as u32) * a0 + i as u32 * a1) / 7;
        }
    } else {
        for i in 1..5 {
            pal[i + 1] = ((5 - i as u32) * a0 + i as u32 * a1) / 5;
        }
        pal[6] = 0;
        pal[7] = 255;
    }
    let mut bits = 0u64;
    for k in 0..6 {
        bits |= (b[2 + k] as u64) << (8 * k);
    }
    for (i, px) in out.iter_mut().enumerate() {
        px[3] = pal[((bits >> (3 * i)) & 7) as usize] as u8;
    }
}

impl Texture {
    /// GPU texture format (low 6 bits of the D3D format): 0x12 DXT1, 0x14 DXT4/5.
    pub fn gpu_format(&self) -> u32 {
        self.format & 0x3f
    }

    /// Bits 6-7 of the D3D format: the endian swap the GPU applies (1 = 8-in-16).
    pub fn endian(&self) -> u32 {
        (self.format >> 6) & 3
    }

    /// Decodes slice `s` into RGBA8 (top row first). The stored rows are linear block rows; with the
    /// 8-in-16 endian mode every 16-bit word is byte-swapped first.
    pub fn decode(&self, s: usize) -> Result<Vec<u8>, String> {
        let bs = match self.gpu_format() {
            0x12 => 8,
            0x14 => 16,
            f => return Err(format!("GPU texture format 0x{f:x} is not decoded")),
        };
        let (w, h) = (self.width as usize, self.height as usize);
        let bw = w.div_ceil(4);
        let slice = self.rows as usize * self.row_bytes as usize;
        let d = self.data.get(s * slice..(s + 1) * slice).ok_or("slice past the data")?;
        let mut out = vec![0u8; w * h * 4];
        let mut px = [[0u8; 4]; 16];
        for by in 0..self.rows as usize {
            for bx in 0..bw {
                let o = by * self.row_bytes as usize + bx * bs;
                let mut blk = [0u8; 16];
                blk[..bs].copy_from_slice(&d[o..o + bs]);
                if self.endian() == 1 {
                    for k in (0..bs).step_by(2) {
                        blk.swap(k, k + 1);
                    }
                }
                if bs == 8 {
                    color_block(&blk[..8], false, &mut px);
                } else {
                    color_block(&blk[8..16], true, &mut px);
                    alpha_block(&blk[..8], &mut px);
                }
                for (i, p) in px.iter().enumerate() {
                    let (x, y) = (bx * 4 + i % 4, by * 4 + i / 4);
                    if x < w && y < h {
                        out[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(p);
                    }
                }
            }
        }
        Ok(out)
    }
}

/// Every texture of one asset: (block index, block type, texture index, texture). Mesh blocks (3) carry
/// prefixed records after their sub-meshes; face texture blocks (2) are a run of plain records.
pub fn of_asset(blob: &[u8]) -> Result<Vec<(usize, u64, usize, Texture)>, String> {
    let s = crate::strb::Strb::open(blob)?;
    let mut out = Vec::new();
    for (bi, b) in s.blocks()?.iter().enumerate() {
        if b.kind != 2 && b.kind != 3 {
            continue;
        }
        let raw = crate::strb::unpack(&blob[b.data..b.data + b.len as usize])?;
        if b.kind == 3 {
            let m = crate::mesh::parse(&raw)?;
            let mut at = m.textures_at;
            for k in 0..m.header[6] as usize {
                let (t, next) = read(&raw, at, true)?;
                out.push((bi, b.kind, k, t));
                at = next;
            }
        } else {
            let mut at = 0;
            let mut k = 0;
            while at + 0x21 <= raw.len() {
                let (t, next) = read(&raw, at, false)?;
                out.push((bi, b.kind, k, t));
                at = next;
                k += 1;
            }
        }
    }
    Ok(out)
}

/// Reads one record (with or without the 8-byte prefix) at `at`; returns it and the next offset.
pub fn read(d: &[u8], mut at: usize, prefix: bool) -> Result<(Texture, usize), String> {
    let (mut offset, mut size_prefix) = (0, 0);
    if prefix {
        let p = Bits::new(d.get(at..at + 8).ok_or("texture prefix past the end")?);
        offset = p.get(0, 32) as u32;
        size_prefix = p.get(32, 32) as u32;
        at += 8;
    }
    let b = Bits::new(d.get(at..at + 0x21).ok_or("texture record past the end")?);
    let mut t = Texture {
        offset,
        size_prefix,
        format: b.get(0, 32) as u32,
        width: b.get(0x20, 32) as u32,
        height: b.get(0x40, 32) as u32,
        size: b.get(0x60, 32) as u32,
        slice_size: b.get(0x80, 32) as u32,
        slices: b.get(0xa0, 32) as u32,
        empty: b.get(0xc0, 1) != 0,
        linear: b.get(0xc1, 1) != 0,
        row_bytes: b.get(0xc2, 32) as u32,
        rows: b.get(0xe2, 32) as u32,
        data: Vec::new(),
    };
    at += 0x21;
    if !t.empty {
        let n = t.slices as usize * t.rows as usize * t.row_bytes as usize;
        t.data = d
            .get(at..at + n)
            .ok_or_else(|| format!("texture data ({n} bytes) past the end"))?
            .to_vec();
        at += n;
    }
    Ok((t, at))
}
