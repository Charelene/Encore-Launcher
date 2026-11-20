//! Turn 10 ForzaTech "Grub" bundles (.modelbin, .swatchbin, .materialbin): header 'burG' u8 major u8 minor;
//! 1.0: u16 count, u32 headerSize, u32 total; 1.1: u16 0, u32 headerSize, u32 total, u32 count. Blob table 24 bytes
//! each (tag, maj, min, u16 metaCount, u32 metaOff, u32 dataOff, u32 size, u32 size2); metadata entries (tag,
//! u16 size<<4|ver, u16 offset from the entry). A port of avd/grub.go (copied there from FH2-BodyTypeTwo's
//! gotool/grub.go, the layout of its port/grub.py); writes back byte for byte.

#[derive(Clone, Debug)]
pub struct Meta {
    pub tag: String,
    pub version: u16,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Blob {
    pub tag: String,
    pub major: u8,
    pub minor: u8,
    pub meta: Vec<Meta>,
    pub data: Vec<u8>,
    pub size2: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct Bundle {
    pub major: u8,
    pub minor: u8,
    pub blobs: Vec<Blob>,
    pub align: usize,
}

fn rev(b: &[u8]) -> String {
    b.iter().rev().map(|&c| c as char).collect()
}

fn rev_bytes(s: &str) -> Vec<u8> {
    s.bytes().rev().collect()
}

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

impl Bundle {
    pub fn parse(b: &[u8]) -> Result<Bundle, String> {
        if b.len() < 16 || &b[..4] != b"burG" {
            return Err("not a Grub bundle".into());
        }
        let mut out = Bundle {
            major: b[4],
            minor: b[5],
            blobs: Vec::new(),
            align: 1,
        };
        let (count, header_size, table) = if out.minor >= 1 {
            (u32le(b, 16), u32le(b, 8), 20)
        } else {
            (u16le(b, 6) as u32, u32le(b, 8), 16)
        };
        if header_size % 4 == 0 {
            out.align = 4;
        }
        let get = |o: usize, n: usize| b.get(o..o + n).ok_or_else(|| "Grub bundle truncated".to_string());
        for i in 0..count as usize {
            let e = table + 24 * i;
            let h = get(e, 24)?;
            let mut bl = Blob {
                tag: rev(&h[0..4]),
                major: h[4],
                minor: h[5],
                meta: Vec::new(),
                data: Vec::new(),
                size2: Some(u32le(h, 20)),
            };
            let mcount = u16le(h, 6) as usize;
            let (moff, doff, dsize) = (u32le(h, 8) as usize, u32le(h, 12) as usize, u32le(h, 16) as usize);
            for j in 0..mcount {
                let me = moff + 8 * j;
                let mh = get(me, 8)?;
                let flags = u16le(mh, 4);
                let rel = u16le(mh, 6) as usize;
                let size = (flags >> 4) as usize;
                bl.meta.push(Meta {
                    tag: rev(&mh[0..4]),
                    version: flags & 0xf,
                    data: get(me + rel, size)?.to_vec(),
                });
            }
            bl.data = get(doff, dsize)?.to_vec();
            out.blobs.push(bl);
        }
        Ok(out)
    }

    pub fn serialize(&self) -> Vec<u8> {
        let table = if self.minor >= 1 { 20 } else { 16 };
        let meta_start = table + 24 * self.blobs.len();
        let mut metabuf = Vec::new();
        let mut meta_off = Vec::with_capacity(self.blobs.len());
        for bl in &self.blobs {
            meta_off.push(meta_start + metabuf.len());
            let n = bl.meta.len();
            let (mut heads, mut payload) = (Vec::new(), Vec::new());
            for (j, m) in bl.meta.iter().enumerate() {
                let rel = 8 * n + payload.len() - 8 * j;
                let mut h = rev_bytes(&m.tag);
                h.resize(4, 0);
                h.extend_from_slice(&((m.data.len() as u16) << 4 | (m.version & 0xf)).to_le_bytes());
                h.extend_from_slice(&(rel as u16).to_le_bytes());
                heads.extend_from_slice(&h);
                payload.extend_from_slice(&m.data);
            }
            metabuf.extend_from_slice(&heads);
            metabuf.extend_from_slice(&payload);
        }
        let align = if self.align == 0 { 4 } else { self.align };
        let mut header_size = meta_start + metabuf.len();
        header_size += (align - header_size % align) % align;
        let mut data = Vec::new();
        let mut data_off = Vec::with_capacity(self.blobs.len());
        for bl in &self.blobs {
            data_off.push(header_size + data.len());
            data.extend_from_slice(&bl.data);
            let pad = (align - data.len() % align) % align;
            data.resize(data.len() + pad, 0);
        }
        let total = header_size + data.len();
        let mut out = b"burG".to_vec();
        out.push(self.major);
        out.push(self.minor);
        if self.minor >= 1 {
            let mut h = [0u8; 14];
            h[2..6].copy_from_slice(&(header_size as u32).to_le_bytes());
            h[6..10].copy_from_slice(&(total as u32).to_le_bytes());
            h[10..14].copy_from_slice(&(self.blobs.len() as u32).to_le_bytes());
            out.extend_from_slice(&h);
        } else {
            let mut h = [0u8; 10];
            h[0..2].copy_from_slice(&(self.blobs.len() as u16).to_le_bytes());
            h[2..6].copy_from_slice(&(header_size as u32).to_le_bytes());
            h[6..10].copy_from_slice(&(total as u32).to_le_bytes());
            out.extend_from_slice(&h);
        }
        for (i, bl) in self.blobs.iter().enumerate() {
            let mut e = rev_bytes(&bl.tag);
            e.resize(4, 0);
            e.push(bl.major);
            e.push(bl.minor);
            e.extend_from_slice(&(bl.meta.len() as u16).to_le_bytes());
            e.extend_from_slice(&(meta_off[i] as u32).to_le_bytes());
            e.extend_from_slice(&(data_off[i] as u32).to_le_bytes());
            e.extend_from_slice(&(bl.data.len() as u32).to_le_bytes());
            e.extend_from_slice(&bl.size2.unwrap_or(bl.data.len() as u32).to_le_bytes());
            out.extend_from_slice(&e);
        }
        out.extend_from_slice(&metabuf);
        out.resize(header_size, 0);
        out.extend_from_slice(&data);
        out
    }

    pub fn first(&self, tag: &str) -> Option<&Blob> {
        self.blobs.iter().find(|b| b.tag == tag)
    }

    pub fn of<'a>(&'a self, tag: &'a str) -> impl Iterator<Item = &'a Blob> + 'a {
        self.blobs.iter().filter(move |b| b.tag == tag)
    }
}

impl Blob {
    pub fn new(tag: &str, major: u8, minor: u8, meta: Vec<Meta>, data: Vec<u8>) -> Blob {
        Blob {
            tag: tag.into(),
            major,
            minor,
            meta,
            data,
            size2: None,
        }
    }

    pub fn get_meta(&self, tag: &str) -> Option<&Meta> {
        self.meta.iter().find(|m| m.tag == tag)
    }

    pub fn name(&self) -> String {
        self.get_meta("Name")
            .map(|m| String::from_utf8_lossy(&m.data).into_owned())
            .unwrap_or_default()
    }

    pub fn ident(&self) -> Option<i32> {
        self.get_meta("Id  ").filter(|m| m.data.len() >= 4).map(|m| u32le(&m.data, 0) as i32)
    }

    pub fn at_least(&self, major: u8, minor: u8) -> bool {
        self.major > major || (self.major == major && self.minor >= minor)
    }
}

impl Meta {
    pub fn new(tag: &str, data: Vec<u8>) -> Meta {
        Meta {
            tag: tag.into(),
            version: 0,
            data,
        }
    }
}
