//! STRB ("Structured Binary"), the container of every avatar asset: the stock pack's blobs, the editor's
//! `.MsLiveAvatarAsset` files and marketplace `avataritems/v2/<id>.bin` downloads.
//!
//! From the reader in AvatarEditor.xex (2.0.17559: header 0x92142068, block iterator 0x92142568 / 0x921423e8,
//! value reader 0x92142208):
//!   0x00  4   "STRB"
//!   0x04  1   header version (0 or 1)
//!   0x05  1   1 = values are little-endian, 0 = big-endian (the files seen so far are 0)
//!   0x06  16  format GUID; avatar assets carry 59BDE08B-4909-4EE4-B991-ADA87B7C0B6B
//!   0x16  1   byte width of a block's type field
//!   0x17  1   byte width of a block's length and count fields
//!   v1: 0x1A 1 alignment; blocks start at (align + 0x1D) & !(align - 1)
//!   v0: alignment 1; blocks start at 0x1A
//! Block: type, length, count (widths from the header), padded to the alignment, then `length` bytes of data
//! padded to the alignment. The next block follows.

pub struct Strb<'a> {
    pub d: &'a [u8],
    pub version: u8,
    pub little_endian: bool,
    pub format: [u8; 16],
    pub type_w: usize,
    pub len_w: usize,
    pub align: usize,
    pub first: usize,
}

#[derive(Debug, Clone)]
pub struct Block {
    pub off: usize,
    pub kind: u64,
    pub len: u64,
    pub count: u64,
    pub data: usize,
}

/// The LZX chunk stream XAM reads mesh and texture blocks through (stream 0x819766b0, refill 0x81976888,
/// chunk header 0x819767e8): chunks of [packed size][output offset][output size] (little-endian u32s),
/// at most 0x9800 bytes in and 0x8000 out, each raw LZX with a 32 KB window and the decoder reset after
/// every chunk (LDIDecompress then LDIResetDecompression).
/// Returns None when the data is not tiled exactly by such chunks.
pub fn chunks(d: &[u8]) -> Option<Vec<(usize, usize, usize, usize)>> {
    let le = |o: usize| u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]]) as usize;
    let mut v = Vec::new();
    let (mut o, mut out) = (0usize, 0usize);
    while o < d.len() {
        if o + 12 > d.len() {
            return None;
        }
        let (packed, at, size) = (le(o), le(o + 4), le(o + 8));
        if packed == 0 || packed > 0x9800 || size == 0 || size > 0x8000 || at != out || o + 12 + packed > d.len() {
            return None;
        }
        v.push((o + 12, packed, at, size));
        o += 12 + packed;
        out += size;
    }
    if v.is_empty() {
        None
    } else {
        Some(v)
    }
}

/// Unpacks a chunked block with the `lzxd` crate (Lonami, MIT OR Apache-2.0).
pub fn unpack(d: &[u8]) -> Result<Vec<u8>, String> {
    let cs = chunks(d).ok_or("not an LZX chunk stream")?;
    let mut out = Vec::new();
    for (o, packed, _at, size) in cs {
        let mut z = lzxd::Lzxd::new(lzxd::WindowSize::KB32);
        let part = z
            .decompress_next(&d[o..o + packed], size)
            .map_err(|e| format!("LZX chunk at 0x{o:x}: {e}"))?;
        out.extend_from_slice(part);
    }
    Ok(out)
}

/// The asset descriptor (block 8): (version, body type, asset kind, slot or component mask, skeleton version).
pub fn descriptor(blob: &[u8]) -> Result<(u8, u8, u32, u32, u8), String> {
    let s = Strb::open(blob)?;
    let b = s.blocks()?.into_iter().find(|b| b.kind == 8).ok_or("no descriptor block")?;
    let d = &blob[b.data..b.data + b.len as usize];
    if d.len() < 14 {
        return Err("descriptor too short".into());
    }
    let bits = crate::mesh::Bits::new(&d[1..]);
    let skel = if d[0] >= 2 { bits.get(104, 8) as u8 } else { 1 };
    Ok((d[0], bits.get(0, 8) as u8, bits.get(8, 32) as u32, bits.get(40, 32) as u32, skel))
}

pub const AVATAR_FORMAT: [u8; 16] = [
    0x59, 0xbd, 0xe0, 0x8b, 0x49, 0x09, 0x4e, 0xe4, 0xb9, 0x91, 0xad, 0xa8, 0x7b, 0x7c, 0x0b, 0x6b,
];

fn up(v: usize, a: usize) -> usize {
    (v + a - 1) & !(a - 1)
}

impl<'a> Strb<'a> {
    pub fn open(d: &'a [u8]) -> Result<Self, String> {
        if d.len() < 0x20 || &d[0..4] != b"STRB" {
            return Err("not a Structured Binary (no STRB magic)".into());
        }
        let version = d[4];
        let little_endian = d[5] != 0;
        let mut format = [0u8; 16];
        format.copy_from_slice(&d[6..22]);
        let (type_w, len_w) = (d[0x16] as usize, d[0x17] as usize);
        let (align, first) = match version {
            0 => (1, 0x1a),
            1 => {
                let a = d[0x1a] as usize;
                if a == 0 || !a.is_power_of_two() {
                    return Err(format!("alignment {a} is not a power of two"));
                }
                (a, (a + 0x1d) & !(a - 1))
            }
            v => return Err(format!("unknown STRB header version {v}")),
        };
        if ![1, 2, 4, 8].contains(&type_w) || ![1, 2, 4, 8].contains(&len_w) {
            return Err(format!("field widths {type_w}/{len_w} are not 1, 2, 4 or 8"));
        }
        Ok(Strb {
            d,
            version,
            little_endian,
            format,
            type_w,
            len_w,
            align,
            first,
        })
    }

    pub fn value(&self, o: usize, w: usize) -> u64 {
        let b = &self.d[o..o + w];
        let mut v = 0u64;
        if self.little_endian {
            for (i, &x) in b.iter().enumerate() {
                v |= (x as u64) << (8 * i);
            }
        } else {
            for &x in b {
                v = v << 8 | x as u64;
            }
        }
        v
    }

    pub fn blocks(&self) -> Result<Vec<Block>, String> {
        let hdr = up(self.type_w + 2 * self.len_w, self.align);
        let mut out = Vec::new();
        let mut o = self.first;
        while o + hdr <= self.d.len() {
            let kind = self.value(o, self.type_w);
            let len = self.value(o + self.type_w, self.len_w);
            let count = self.value(o + self.type_w + self.len_w, self.len_w);
            let data = o + hdr;
            if data as u64 + len > self.d.len() as u64 {
                return Err(format!("block at 0x{o:x} (type {kind}) runs {len} bytes past the end"));
            }
            out.push(Block {
                off: o,
                kind,
                len,
                count,
                data,
            });
            o = data + up(len as usize, self.align);
        }
        if o != self.d.len() && o < self.d.len() {
            return Err(format!("{} bytes left after the last block at 0x{o:x}", self.d.len() - o));
        }
        Ok(out)
    }
}
