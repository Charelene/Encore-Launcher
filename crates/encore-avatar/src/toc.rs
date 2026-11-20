//! AvatarAssetPack.toc: the stock avatar asset pack that XAM reads from package FFFE07DF00000002 ("AvatarAsset").
//!
//! Layout read from the file itself (2.0.17559), field meanings marked as such where they are still inferred:
//!   0x00  16  pack GUID
//!   0x10   8  the tail every stock asset id shares (01 C8 F1 09 A1 9C B2 E0 here, C1 in asset ids)
//!   0x18   4  version (2)
//!   0x1C   4  record count
//!   0x20   4  (2)
//!   0x24   4  (0)
//!   0x28   4  name slots per record (18)
//!   0x2C   4  (0)
//!   0x30      records, 0x10C bytes each
//!   then      UTF-16BE name pool, then the records' STRB blobs back to back
//! Record:
//!   +0x00  4  flags
//!   +0x04  4  four bytes (01 01 01 00 / 02 02 01 00 / 03 03 11 00 ...)
//!   +0x08 0x90 more fields (mostly zero; dumped raw until named)
//!   +0x98  4  (u32)
//!   +0x9C 16  asset id
//!   +0xAC 16  (zero so far)
//!   +0xBC 18*4 name offsets (one per language slot) into the pool; slot 0 the internal name, slot 1 English
//!   +0x104 4  blob offset
//!   +0x108 4  blob size
//! AvatarAssetPackLegacyV1.toc is version 1: a 0x28-byte header (no slot count, 13 slots), records of 0xF8.

pub struct Toc<'a> {
    /// The file: borrowed (avdump), or owned (`open_owned`: the editor keeps the pack it read).
    pub d: std::borrow::Cow<'a, [u8]>,
    pub version: u32,
    pub count: usize,
    pub slots: usize,
    first: usize,
    rec: usize,
}

pub struct Rec<'a> {
    pub raw: &'a [u8],
    slots: usize,
}

fn be32(d: &[u8], o: usize) -> u32 {
    u32::from_be_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}

impl Toc<'static> {
    /// A TOC that keeps its file.
    pub fn open_owned(d: Vec<u8>) -> Result<Toc<'static>, String> {
        let t = Toc::open(&d)?;
        let (version, count, slots, first, rec) = (t.version, t.count, t.slots, t.first, t.rec);
        Ok(Toc {
            d: std::borrow::Cow::Owned(d),
            version,
            count,
            slots,
            first,
            rec,
        })
    }
}

impl<'a> Toc<'a> {
    pub fn open(d: &'a [u8]) -> Result<Self, String> {
        if d.len() < 0x30 {
            return Err("file too short".into());
        }
        let version = be32(d, 0x18);
        let count = be32(d, 0x1c) as usize;
        let (first, slots) = match version {
            1 => (0x28, 13),
            2 => (0x30, be32(d, 0x28) as usize),
            v => return Err(format!("unknown TOC version {v}")),
        };
        let rec = 0xbc + 4 * slots + 8;
        if first + count * rec > d.len() {
            return Err(format!("{count} records do not fit in {} bytes", d.len()));
        }
        Ok(Toc {
            d: std::borrow::Cow::Borrowed(d),
            version,
            count,
            slots,
            first,
            rec,
        })
    }

    pub fn rec(&self, i: usize) -> Rec<'_> {
        let o = self.first + i * self.rec;
        Rec {
            raw: &self.d[o..o + self.rec],
            slots: self.slots,
        }
    }

    pub fn string(&self, off: u32) -> String {
        let mut v = Vec::new();
        let mut o = off as usize;
        while o + 1 < self.d.len() {
            let c = u16::from_be_bytes([self.d[o], self.d[o + 1]]);
            if c == 0 {
                break;
            }
            v.push(c);
            o += 2;
        }
        String::from_utf16_lossy(&v)
    }
}

impl Rec<'_> {
    pub fn u32(&self, o: usize) -> u32 {
        be32(self.raw, o)
    }
    pub fn flags(&self) -> u32 {
        self.u32(0)
    }
    pub fn tag(&self) -> [u8; 4] {
        [self.raw[4], self.raw[5], self.raw[6], self.raw[7]]
    }
    pub fn id(&self) -> String {
        guid(&self.raw[0x9c..0xac])
    }
    pub fn name_off(&self, slot: usize) -> u32 {
        self.u32(0xbc + 4 * slot)
    }
    pub fn blob(&self) -> (u32, u32) {
        let o = 0xbc + 4 * self.slots;
        (self.u32(o), self.u32(o + 4))
    }
}

/// A GUID as the 360 stores it (all fields big-endian), printed the usual way.
pub fn guid(b: &[u8]) -> String {
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}
