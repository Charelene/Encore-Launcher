//! STFS (the CON / LIVE / PIRS package format of the Xbox 360), read-only.
//!
//! Layout as Velocity (hetelek/Velocity, GPL-3.0, `XboxInternals/Stfs/StfsPackage.cpp`) and Xenia
//! (xenia-project/xenia, BSD-3-Clause, `src/xenia/vfs/devices/stfs_container_device.cc`) read it:
//! 0x1000-byte blocks after the header, a level-0 hash table in front of every 0xAA data blocks and a
//! level-1 table every 0x70E4 blocks; "female" packages (volume descriptor bit 0 set) keep one copy of
//! each hash table, "male" ones two. A file's blocks are consecutive when its entry says so, otherwise
//! each block's hash entry names the next one.

pub struct Package<'a> {
    d: &'a [u8],
    first_table: usize,
    sex: u32,
    step0: u32,
    pub display_name: String,
    pub title_id: u32,
    pub content_type: u32,
    pub entries: Vec<Entry>,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    pub consecutive: bool,
    pub start: u32,
    #[allow(dead_code)]
    pub blocks: u32,
    pub parent: u16,
    pub size: u32,
}

fn be32(d: &[u8], o: usize) -> Result<u32, String> {
    d.get(o..o + 4)
        .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| format!("read past the end at 0x{o:x}"))
}
fn le24(b: &[u8]) -> u32 {
    b[0] as u32 | (b[1] as u32) << 8 | (b[2] as u32) << 16
}
fn be24(b: &[u8]) -> u32 {
    (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32
}

impl<'a> Package<'a> {
    pub fn open(d: &'a [u8]) -> Result<Self, String> {
        let magic = d.get(0..4).ok_or("file too short")?;
        if magic != b"CON " && magic != b"LIVE" && magic != b"PIRS" {
            return Err("not an STFS package (no CON/LIVE/PIRS magic)".into());
        }
        let header_size = be32(d, 0x340)? as usize;
        let content_type = be32(d, 0x344)?;
        let title_id = be32(d, 0x360)?;
        let vd = 0x379;
        if d.get(vd) != Some(&0x24) {
            return Err("volume descriptor is not STFS (size byte is not 0x24)".into());
        }
        let sex = (!d[vd + 2] as u32) & 1;
        let ft_count = u16::from_le_bytes([d[vd + 3], d[vd + 4]]) as u32;
        let ft_block = le24(&d[vd + 5..vd + 8]);
        let name_bytes = d.get(0x411..0x411 + 0x80).ok_or("header too short")?;
        let display_name = String::from_utf16_lossy(
            &name_bytes
                .chunks(2)
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .take_while(|&c| c != 0)
                .collect::<Vec<_>>(),
        );
        let mut p = Package {
            d,
            first_table: (header_size + 0xfff) & !0xfff,
            sex,
            step0: if sex == 0 { 0xab } else { 0xac },
            display_name,
            title_id,
            content_type,
            entries: Vec::new(),
        };
        let table = p.read_chain(ft_block, ft_count, false)?;
        for e in table.chunks(0x40) {
            let flags = e[0x28];
            let len = (flags & 0x3f) as usize;
            if len == 0 {
                break;
            }
            p.entries.push(Entry {
                name: String::from_utf8_lossy(&e[..len.min(0x28)]).into_owned(),
                dir: flags & 0x80 != 0,
                consecutive: flags & 0x40 != 0,
                blocks: le24(&e[0x2c..0x2f]),
                start: le24(&e[0x2f..0x32]),
                parent: u16::from_be_bytes([e[0x32], e[0x33]]),
                size: u32::from_be_bytes([e[0x34], e[0x35], e[0x36], e[0x37]]),
            });
        }
        Ok(p)
    }

    fn data_block(&self, b: u32) -> u32 {
        let s = self.sex;
        let r = (((b + 0xaa) / 0xaa) << s) + b;
        if b < 0xaa {
            r
        } else if b < 0x70e4 {
            r + (((b + 0x70e4) / 0x70e4) << s)
        } else {
            (1 << s) + r + (((b + 0x70e4) / 0x70e4) << s)
        }
    }

    fn level0_hash_block(&self, b: u32) -> u32 {
        if b < 0xaa {
            return 0;
        }
        let mut n = (b / 0xaa) * self.step0;
        n += ((b / 0x70e4) + 1) << self.sex;
        if b / 0x70e4 == 0 {
            n
        } else {
            n + (1 << self.sex)
        }
    }

    fn block(&self, b: u32) -> Result<&'a [u8], String> {
        let o = self.first_table + ((self.data_block(b) as usize) << 12);
        self.d
            .get(o..o + 0x1000)
            .ok_or_else(|| format!("block {b} lies past the end of the file"))
    }

    fn next_block(&self, b: u32) -> Result<u32, String> {
        let o = self.first_table + ((self.level0_hash_block(b) as usize) << 12) + (b % 0xaa) as usize * 0x18;
        let e = self
            .d
            .get(o..o + 0x18)
            .ok_or_else(|| format!("hash entry of block {b} lies past the end"))?;
        Ok(be24(&e[0x15..0x18]))
    }

    fn read_chain(&self, start: u32, count: u32, consecutive: bool) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity(count as usize * 0x1000);
        let mut b = start;
        for i in 0..count {
            out.extend_from_slice(self.block(b)?);
            if i + 1 < count {
                b = if consecutive { b + 1 } else { self.next_block(b)? };
            }
        }
        Ok(out)
    }

    pub fn read(&self, e: &Entry) -> Result<Vec<u8>, String> {
        let n = (e.size as u64).div_ceil(0x1000) as u32;
        let mut v = self.read_chain(e.start, n, e.consecutive)?;
        v.truncate(e.size as usize);
        Ok(v)
    }

    /// Path of an entry inside the package, with `/` between folders.
    pub fn path(&self, i: usize) -> String {
        let mut parts = vec![self.entries[i].name.clone()];
        let mut p = self.entries[i].parent;
        let mut guard = 0;
        while p != 0xffff && (p as usize) < self.entries.len() && guard < 64 {
            parts.push(self.entries[p as usize].name.clone());
            p = self.entries[p as usize].parent;
            guard += 1;
        }
        parts.reverse();
        parts.join("/")
    }
}
