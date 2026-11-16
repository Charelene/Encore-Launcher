//! Unencrypted XEX2 modules: the memory image ("normal" = LZX compressed, the flash modules; "basic" = runs of zeros cut out, the loose
//! modules; or stored) and its resources (name, address, size; the UI packs are XUIZ). LZX as libmspack's lzxd.c decodes it.

use std::collections::HashMap;
use std::path::Path;

fn be32(d: &[u8], o: usize) -> Result<u32, String> {
    d.get(o..o + 4)
        .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| "XEX header past the end".into())
}

struct Bits<'a> {
    d: &'a [u8],
    pos: usize,
    buf: u64,
    n: u32,
}

impl Bits<'_> {
    fn word(&self, at: usize) -> u64 {
        let lo = *self.d.get(at).unwrap_or(&0) as u64;
        let hi = *self.d.get(at + 1).unwrap_or(&0) as u64;
        lo | (hi << 8)
    }
    /// 16-bit little-endian words, most significant bit first.
    fn read(&mut self, count: u32) -> u32 {
        while self.n < count {
            self.buf = (self.buf << 16) | self.word(self.pos);
            self.pos += 2;
            self.n += 16;
        }
        self.n -= count;
        let v = (self.buf >> self.n) as u32;
        self.buf &= (1u64 << self.n) - 1;
        v
    }
    fn align(&mut self) {
        self.buf = 0;
        self.n = 0;
    }
}

/// Canonical Huffman decode table: (length, code) -> symbol.
struct Tree(HashMap<(u32, u32), usize>);

impl Tree {
    fn new(lens: &[u8]) -> Tree {
        let mut t = HashMap::new();
        let mut code = 0u32;
        for len in 1..=16u8 {
            for (sym, &l) in lens.iter().enumerate() {
                if l == len {
                    t.insert((len as u32, code), sym);
                    code += 1;
                }
            }
            code <<= 1;
        }
        Tree(t)
    }
    fn sym(&self, b: &mut Bits) -> Result<usize, String> {
        let mut code = 0;
        for len in 1..=16 {
            code = (code << 1) | b.read(1);
            if let Some(&s) = self.0.get(&(len, code)) {
                return Ok(s);
            }
        }
        Err("LZX: bad Huffman code".into())
    }
}

fn read_lens(b: &mut Bits, lens: &mut [u8], first: usize, last: usize) -> Result<(), String> {
    let pre_lens: Vec<u8> = (0..20).map(|_| b.read(4) as u8).collect();
    let pre = Tree::new(&pre_lens);
    let mut x = first;
    while x < last {
        let z = pre.sym(b)?;
        let run;
        match z {
            17 => {
                run = b.read(4) as usize + 4;
                lens[x..x + run].fill(0);
            }
            18 => {
                run = b.read(5) as usize + 20;
                lens[x..x + run].fill(0);
            }
            19 => {
                run = b.read(1) as usize + 4;
                let z2 = pre.sym(b)? as i32;
                let v = ((lens[x] as i32 - z2).rem_euclid(17)) as u8;
                lens[x..x + run].fill(v);
            }
            _ => {
                run = 1;
                lens[x] = ((lens[x] as i32 - z as i32).rem_euclid(17)) as u8;
            }
        }
        x += run;
    }
    Ok(())
}

pub fn lzx(data: &[u8], window_bits: u32, out_len: usize) -> Result<Vec<u8>, String> {
    let mut extra = [0u32; 51];
    let mut base = [0u32; 51];
    for i in 0..51 {
        extra[i] = ((i as i32 >> 1) - 1).clamp(0, 17) as u32;
        base[i] = (0..i).map(|j| 1u32 << extra[j]).sum();
    }
    let slots = match window_bits {
        20 => 42,
        21 => 50,
        w => (w * 2) as usize,
    };
    let main_n = 256 + (slots << 3);
    let mut b = Bits {
        d: data,
        pos: 0,
        buf: 0,
        n: 0,
    };
    let mut out: Vec<u8> = Vec::with_capacity(out_len);
    let mut main_lens = vec![0u8; main_n + 64];
    let mut len_lens = vec![0u8; 250 + 64];
    let (mut main, mut length, mut aligned): (Option<Tree>, Option<Tree>, Option<Tree>) = (None, None, None);
    let (mut r0, mut r1, mut r2) = (1usize, 1usize, 1usize);
    let (mut btype, mut blen, mut remaining) = (0u32, 0usize, 0usize);
    if b.read(1) != 0 {
        return Err("LZX: Intel E8 preprocessing is set".into());
    }
    while out.len() < out_len {
        let frame_end = (out.len() + 32768).min(out_len);
        while out.len() < frame_end {
            if remaining == 0 {
                if btype == 3 && blen & 1 == 1 {
                    b.pos += 1;
                }
                btype = b.read(3);
                blen = ((b.read(16) as usize) << 8) | b.read(8) as usize;
                remaining = blen;
                match btype {
                    1 | 2 => {
                        if btype == 2 {
                            let al: Vec<u8> = (0..8).map(|_| b.read(3) as u8).collect();
                            aligned = Some(Tree::new(&al));
                        }
                        read_lens(&mut b, &mut main_lens, 0, 256)?;
                        read_lens(&mut b, &mut main_lens, 256, main_n)?;
                        main = Some(Tree::new(&main_lens[..main_n]));
                        read_lens(&mut b, &mut len_lens, 0, 249)?;
                        length = Some(Tree::new(&len_lens[..249]));
                    }
                    3 => {
                        if b.n == 0 {
                            b.pos += 2;
                        }
                        b.align();
                        let rd = |o: usize| u32::from_le_bytes(data.get(o..o + 4).map(|s| s.try_into().unwrap()).unwrap_or([0; 4])) as usize;
                        (r0, r1, r2) = (rd(b.pos), rd(b.pos + 4), rd(b.pos + 8));
                        b.pos += 12;
                    }
                    t => return Err(format!("LZX: bad block type {t}")),
                }
            }
            let run = remaining.min(frame_end - out.len());
            remaining -= run;
            if btype == 3 {
                out.extend_from_slice(data.get(b.pos..b.pos + run).ok_or("LZX: stored block past the end")?);
                b.pos += run;
                continue;
            }
            let stop = out.len() + run;
            let (mt, lt) = (main.as_ref().ok_or("LZX: no tree")?, length.as_ref().ok_or("LZX: no tree")?);
            while out.len() < stop {
                let mut m = mt.sym(&mut b)?;
                if m < 256 {
                    out.push(m as u8);
                    continue;
                }
                m -= 256;
                let mut mlen = m & 7;
                if mlen == 7 {
                    mlen += lt.sym(&mut b)?;
                }
                mlen += 2;
                let slot = m >> 3;
                let off;
                if slot > 2 {
                    let ex = extra[slot];
                    let mut o = base[slot] as usize - 2;
                    if btype == 2 && ex >= 3 {
                        o += ((b.read(ex - 3) as usize) << 3) + aligned.as_ref().ok_or("LZX: no aligned tree")?.sym(&mut b)?;
                    } else if ex > 0 {
                        o += b.read(ex) as usize;
                    }
                    (r2, r1, r0) = (r1, r0, o);
                    off = o;
                } else if slot == 0 {
                    off = r0;
                } else if slot == 1 {
                    off = r1;
                    (r1, r0) = (r0, off);
                } else {
                    off = r2;
                    (r2, r0) = (r0, off);
                }
                if off > out.len() || off == 0 {
                    return Err("LZX: match before the start".into());
                }
                for _ in 0..mlen {
                    let c = out[out.len() - off];
                    out.push(c);
                }
            }
            if out.len() != stop {
                return Err("LZX: a match ran past its block".into());
            }
        }
        b.align();
    }
    Ok(out)
}

/// (memory image, image base, [(resource name, address, size)])
pub type Image = (Vec<u8>, u32, Vec<(String, u32, u32)>);

/// -> (memory image, image base, [(resource name, address, size)])
pub fn image(d: &[u8]) -> Result<Image, String> {
    if d.get(..4) != Some(b"XEX2") {
        return Err("not a XEX2 module".into());
    }
    let (pe_off, sec) = (be32(d, 8)? as usize, be32(d, 0x10)? as usize);
    let mut hdr = HashMap::new();
    for i in 0..be32(d, 0x14)? as usize {
        hdr.insert(be32(d, 0x18 + i * 8)?, be32(d, 0x1c + i * 8)? as usize);
    }
    let (image_size, base) = (be32(d, sec + 4)? as usize, be32(d, sec + 0x110)?);
    let ff = *hdr.get(&0x3FF).ok_or("no file format header")?;
    let enc = u16::from_be_bytes([d[ff + 4], d[ff + 5]]);
    let comp = u16::from_be_bytes([d[ff + 6], d[ff + 7]]);
    if enc != 0 {
        return Err("the module is encrypted".into());
    }
    let img = match comp {
        2 => {
            let (window, mut block) = (be32(d, ff + 8)?, be32(d, ff + 12)? as usize);
            let (mut p, mut stream) = (pe_off, Vec::new());
            while block != 0 {
                let next = be32(d, p)? as usize;
                let mut q = p + 24;
                loop {
                    let n = u16::from_be_bytes([d[q], d[q + 1]]) as usize;
                    if n == 0 {
                        break;
                    }
                    stream.extend_from_slice(&d[q + 2..q + 2 + n]);
                    q += 2 + n;
                }
                p += block;
                block = next;
            }
            lzx(&stream, 31 - window.leading_zeros(), image_size)?
        }
        1 => {
            let (mut img, mut p) = (Vec::new(), pe_off);
            let mut o = ff + 8;
            while o < ff + be32(d, ff)? as usize {
                let (ds, zs) = (be32(d, o)? as usize, be32(d, o + 4)? as usize);
                img.extend_from_slice(&d[p..p + ds]);
                img.resize(img.len() + zs, 0);
                p += ds;
                o += 8;
            }
            img
        }
        0 => d[pe_off..pe_off + image_size].to_vec(),
        c => return Err(format!("compression type {c}")),
    };
    let mut res = Vec::new();
    if let Some(&r) = hdr.get(&0x2FF) {
        let mut o = r + 4;
        while o < r + be32(d, r)? as usize {
            let name = String::from_utf8_lossy(&d[o..o + 8]).trim_end_matches('\0').to_string();
            res.push((name, be32(d, o + 8)?, be32(d, o + 12)?));
            o += 16;
        }
    }
    Ok((img, base, res))
}

pub fn extract(xex: &Path, out: &Path) -> Result<(), String> {
    let d = std::fs::read(xex).map_err(|e| format!("{}: {e}", xex.display()))?;
    let (img, base, res) = image(&d)?;
    let module = xex.file_name().unwrap().to_string_lossy().replace("$flash_", "");
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    std::fs::write(out.join(format!("{module}.image")), &img).map_err(|e| e.to_string())?;
    for (name, addr, size) in res {
        let at = (addr - base) as usize;
        let blob = img.get(at..at + size as usize).ok_or(format!("{name}: past the image"))?;
        if blob.get(..4) != Some(b"XUIZ") {
            println!("{name}: not a pack, skipped");
            continue;
        }
        let dir = out.join(format!("{module}.{name}"));
        for e in crate::xzp::parse(blob)? {
            let p = dir.join(e.name.replace('\\', "/"));
            std::fs::create_dir_all(p.parent().unwrap()).map_err(|x| x.to_string())?;
            std::fs::write(&p, &e.data).map_err(|x| x.to_string())?;
        }
        println!("{}", dir.display());
    }
    Ok(())
}
