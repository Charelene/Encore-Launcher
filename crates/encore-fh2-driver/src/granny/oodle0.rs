//! Granny's Oodle0 decompressor (section format 1), as the Granny 2.9.20.1 runtime inside Forza Horizon 2's exe
//! (forza_durango_release_final.exe 1.0.0.64, `granny_oodle0_compression.cpp`) runs it. Reimplemented from the
//! decompiled functions of FH2MP's Ghidra export of that exe; nothing of RAD's code is copied:
//!
//!   0x1edd50  GrannyDecompressData: format 1 goes to 0x205c30 (format 2 to 0x1f6eb0, not used by FH2's files)
//!   0x205c30  Oodle0 decompress: three parameter blocks of 12 bytes, then an arithmetic-coded stream; the output is
//!             decoded in three runs (up to the section's First16Bit, First8Bit and expanded size), each with models
//!             set up afresh from its parameter block
//!   0x205550  the models of one run: literals, 65 match-length models (chosen by the previous length symbol),
//!             a distance's low two bits and its high bits
//!   0x205a10  one token: a length symbol, then a literal (symbol 0) or a match (length, distance)
//!   0x20bb40  one symbol from an adaptive model; slot 0 is the escape that brings in a new symbol, whose value
//!             then comes uniformly from the model's range
//!   0x20b3f0  the slot under a cumulative count, through 16 bucket bounds
//!   0x20b2d0  a count added to a slot and the bounds above it (pairs of 16-bit bounds added as one 32-bit word,
//!             carries included, as the exe does)
//!   0x20b860  the rescale once a model's total passes 0x3fff: counts halved, rare symbols dropped
//!   0x20b210  the bucket width for a model's size
//!   0x20afa0  the arithmetic decoder's step and renormalisation; bits are read from 32-bit words low bit first
//!             and enter the code high bit first (the nibble table at 0x2360340 is a 4-bit reversal, the one at
//!             0x235fd38 a 3-bit reversal)
//!
//! The long match lengths (symbols 61..64) are the table at 0x2360204 + 4 * symbol: 128, 192, 256, 512.
//! NOT VERIFIED: no file the build reads uses format 1 (`fh2driver gr2-compare --all` counts the sections of all 7687
//! .gr2 in FH2's and FH3's driver folders: 7687 stored, 53809 Oodle1, none Oodle0); oodle1.rs is the one proven
//! byte-identical. This one is kept for completeness, ported the same way.

const LONG_LEN: [u32; 4] = [128, 192, 256, 512];

fn rev4(v: u32) -> u32 {
    let v = v & 0xf;
    ((v & 1) << 3) | ((v & 2) << 1) | ((v & 4) >> 1) | ((v & 8) >> 3)
}

fn rev3(v: u32) -> u32 {
    let v = v & 7;
    ((v & 1) << 2) | (v & 2) | ((v & 4) >> 2)
}

/// The arithmetic decoder (0x20afa0's state: word pointer, bit buffer, bits in it, high, low, code).
struct Decoder<'a> {
    src: &'a [u8],
    word: usize,
    bits: u32,
    nbits: u32,
    high: u32,
    low: u32,
    code: u32,
}

impl Decoder<'_> {
    fn next_word(&mut self) -> u32 {
        let o = self.word * 4;
        self.word += 1;
        // past the end of the section's data the stream reads zeros (the emulated run had zero padding there)
        let mut b = [0u8; 4];
        for (k, x) in b.iter_mut().enumerate() {
            *x = self.src.get(o + k).copied().unwrap_or(0);
        }
        u32::from_le_bytes(b)
    }

    /// (code - low + 1) * total - 1, over the range: the cumulative count the code points at.
    fn target(&self, total: u32) -> u32 {
        let num = (self.code.wrapping_sub(self.low).wrapping_add(1) as i32 as i64 as u64)
            .wrapping_mul(total as u64)
            .wrapping_sub(1);
        let den = self.high.wrapping_sub(self.low).wrapping_add(1) as i32 as i64 as u64;
        ((num as i64) / (den as i64)) as u32
    }

    /// 0x20afa0: narrow to [start, start + freq) of total, then shift out the settled bits.
    fn update(&mut self, start: u32, freq: u32, total: u32) {
        let low = self.low;
        let range = (self.high as i32).wrapping_sub(low as i32).wrapping_add(1) as i64 as u64;
        let total = total as u64;
        let mut hi = low
            .wrapping_sub(1)
            .wrapping_add((((start.wrapping_add(freq)) as u64).wrapping_mul(range) as i64 / total as i64) as u32);
        let mut lo = low.wrapping_add((((start as u64).wrapping_mul(range)) as i64 / total as i64) as u32);
        let mut code = self.code;
        if (lo ^ hi) >> 30 & 1 == 0 {
            if (lo ^ hi) & 0x7f80_0000 == 0 {
                let mut bc = self.nbits;
                loop {
                    lo <<= 8;
                    hi = hi << 8 | 0xff;
                    let v;
                    if bc < 8 {
                        let w = self.next_word();
                        v = w << bc | self.bits;
                        self.bits = w >> ((8 - bc) & 0x1f);
                        bc += 0x18;
                    } else {
                        v = self.bits;
                        bc -= 8;
                        self.bits = v >> 8;
                    }
                    code = rev4(v) << 4 | rev4((v & 0xff) >> 4) | code << 8;
                    if (lo ^ hi) & 0x7f80_0000 != 0 {
                        break;
                    }
                }
                self.nbits = bc;
            }
            if (lo ^ hi) & 0x7800_0000 == 0 {
                let bc = self.nbits;
                lo <<= 4;
                hi = hi << 4 | 0xf;
                let v;
                if bc < 4 {
                    let w = self.next_word();
                    self.nbits = bc + 0x1c;
                    v = w << bc | self.bits;
                    self.bits = w >> ((4 - bc) & 0x1f);
                } else {
                    v = self.bits;
                    self.bits = v >> 4;
                    self.nbits = bc - 4;
                }
                code = code << 4 | rev4(v);
            }
            if (lo ^ hi) >> 30 & 1 == 0 {
                let mut bc = self.nbits;
                loop {
                    lo = lo.wrapping_mul(2);
                    hi = hi.wrapping_mul(2) | 1;
                    let v;
                    if bc == 0 {
                        bc = 0x1f;
                        v = self.next_word();
                    } else {
                        v = self.bits;
                        bc -= 1;
                    }
                    self.bits = v >> 1;
                    code = code.wrapping_mul(2) | (v & 1);
                    if (lo ^ hi) >> 30 & 1 != 0 {
                        break;
                    }
                }
                self.nbits = bc;
            }
        }
        let mut t = lo >> 0x1d & 1;
        while t != 0 && (hi >> 0x1d & 1) == 0 {
            t = lo & 0x1fff_ffff;
            lo = t.wrapping_mul(2);
            hi = hi.wrapping_mul(2) | 0x4000_0001;
            let v;
            if self.nbits == 0 {
                self.nbits = 0x1f;
                v = self.next_word();
                self.bits = v >> 1;
            } else {
                v = self.bits;
                self.bits = v >> 1;
                self.nbits -= 1;
            }
            code = (code ^ 0x2000_0000).wrapping_mul(2) | (v & 1);
            t >>= 0x1c;
        }
        self.code = code & 0x7fff_ffff;
        self.high = hi & 0x7fff_ffff;
        self.low = lo & 0x7fff_ffff;
    }

    /// A value spread evenly over 0..range (a new symbol's value).
    fn uniform(&mut self, range: u32) -> u32 {
        let v = self.target(range);
        self.update(v, 1, range);
        v
    }
}

/// One adaptive model: `u` is its 64-byte header as 16-bit words (0..14 the bucket bounds, 15 the total, 16 the
/// number of symbols, 18 the first slot of the last bucket, 19 the bucket shift, 20 the bucket width, 22 the most
/// symbols it takes), then a count and a value per slot.
struct Model {
    u: [u16; 32],
    freq: Vec<u16>,
    vals: Vec<u16>,
}

enum Sym {
    Val(u16),
    /// The escape: a new symbol in this slot, its value still to be read.
    New(usize),
}

impl Model {
    /// 0x20b370 (and the same set-up inline in 0x205550): a model for up to `max` symbols, the escape counted 3.
    fn new(max: u32) -> Model {
        let slots = ((max + 5) & !3) as usize;
        let mut m = Model {
            u: [0; 32],
            freq: vec![0; slots],
            vals: vec![0; slots],
        };
        m.u[0x16] = max as u16;
        m.buckets(max + 1);
        m.add(0, 0x30003);
        m
    }

    /// 0x20b210
    fn buckets(&mut self, n: u32) {
        if n < 6 {
            self.u[0x13] = 0xf;
            self.u[0x14] = 0;
            self.u[0x12] = 0;
            return;
        }
        let mut best = u32::MAX;
        let mut best_shift = 0u32;
        let mut s = 0u32;
        let mut step = 1u32;
        loop {
            let mut k = (n - 1 + step) / step;
            if k > 0x10 {
                k = 0x10;
            }
            let mut r = n.wrapping_sub((k - 1).wrapping_mul(step));
            if r < step {
                r = step;
            }
            if r < best {
                best_shift = s;
                best = r;
            }
            if n < step {
                break;
            }
            step = step.rotate_left(1);
            s += 1;
            if s >= 0x10 {
                break;
            }
        }
        let w = 1u16.wrapping_shl(best_shift);
        self.u[0x13] = best_shift as u16;
        self.u[0x14] = w;
        self.u[0x12] = w.wrapping_mul(0xf);
    }

    fn pair_add(&mut self, k: usize, inc: u32) {
        let p = (self.u[2 * k] as u32 | (self.u[2 * k + 1] as u32) << 16).wrapping_add(inc);
        self.u[2 * k] = p as u16;
        self.u[2 * k + 1] = (p >> 16) as u16;
    }

    /// 0x20b2d0: `inc` (its low half, and as a 32-bit word on pairs of bounds) added to a slot.
    fn add(&mut self, slot: u32, inc: u32) {
        let lo = inc as u16;
        if self.u[0x12] as u32 <= slot {
            self.u[0xf] = self.u[0xf].wrapping_add(lo);
        } else {
            let mut b = slot >> (self.u[0x13] & 0x1f);
            if b & 1 != 0 {
                self.u[b as usize] = self.u[b as usize].wrapping_add(lo);
                b += 1;
            }
            for k in (b >> 1) as usize..8 {
                self.pair_add(k, inc);
            }
        }
        let s = slot as usize;
        self.freq[s] = self.freq[s].wrapping_add(lo);
    }

    fn bucket_of(&self, slot: u32) -> usize {
        if slot < self.u[0x12] as u32 {
            (slot >> (self.u[0x13] & 0x1f)) as usize
        } else {
            0xf
        }
    }

    /// 0x20b3f0: the slot whose counts cover `x` and the count before it; the bounds from that slot's bucket up
    /// and the total gain one.
    fn lookup(&mut self, x: u32) -> (usize, u32) {
        let x16 = x as u16;
        let mut b = 0xf;
        for k in 0..15 {
            if x16 < self.u[k] {
                b = k;
                break;
            }
        }
        for k in b..16 {
            self.u[k] = self.u[k].wrapping_add(1);
        }
        let (mut slot, mut start) = if b == 0xf {
            (self.u[0x12] as usize, self.u[0xe] as u32)
        } else {
            (b << (self.u[0x13] & 0x1f), if b == 0 { 0 } else { self.u[b - 1] as u32 })
        };
        let f = |m: &Model, s: usize| m.freq.get(s).copied().unwrap_or(0) as u32;
        loop {
            let end = f(self, slot) + start;
            if x < end || slot + 1 >= self.freq.len() {
                return (slot.min(self.freq.len() - 1), start);
            }
            let next = f(self, slot + 1) + end;
            if x < next {
                return (slot + 1, end);
            }
            slot += 2;
            start = next;
        }
    }

    /// 0x20b860
    fn rescale(&mut self) {
        let count = self.u[0x10] as u32;
        self.buckets(count + 1);
        self.freq[0] >>= 1;
        let mut sums = [0u32; 16];
        let esc = if self.u[0x12] != 0 { 0 } else { 0xf };
        sums[esc] = self.freq[0] as u32;
        let mut best_i = 0u32;
        let mut best_f = 0u32;
        let mut i = 1u32;
        if self.u[0x10] != 0 {
            'outer: loop {
                let s = i as usize;
                while self.freq[s] < 2 {
                    let last = self.u[0x10] as usize;
                    if last as u32 <= i {
                        self.freq[s] = 0;
                        self.u[0x10] = self.u[0x10].wrapping_sub(1);
                        break 'outer;
                    }
                    self.freq[s] = self.freq[last];
                    self.freq[last] = 0;
                    self.vals[s] = self.vals[last];
                    self.u[0x10] = self.u[0x10].wrapping_sub(1);
                }
                self.freq[s] >>= 1;
                let f = self.freq[s] as u32;
                if best_f < f {
                    best_f = f;
                    best_i = i;
                }
                let b = self.bucket_of(i);
                i += 1;
                sums[b] = sums[b].wrapping_add(f);
                if i > self.u[0x10] as u32 {
                    break;
                }
            }
            if best_f != 0 {
                let count = self.u[0x10] as u32;
                let lim = self.u[0x12] as u32;
                let sh = (self.u[0x13] & 0x1f) as u32;
                let mut t = if count < lim { (count >> sh) << sh } else { lim };
                if t == 0 {
                    t = 1;
                }
                if best_i != t {
                    let (ts, bs) = (t as usize, best_i as usize);
                    let f1 = self.freq[ts] as u32;
                    let f2 = self.freq[bs] as u32;
                    self.freq[ts] = f2 as u16;
                    let bt = self.bucket_of(t);
                    sums[bt] = sums[bt].wrapping_add(f2.wrapping_sub(f1));
                    let bb = self.bucket_of(best_i);
                    self.freq[bs] = f1 as u16;
                    sums[bb] = sums[bb].wrapping_add(f1.wrapping_sub(f2));
                    self.vals.swap(ts, bs);
                }
            }
        }
        if self.u[0x10] != self.u[0x16] && self.freq[0] == 0 {
            self.freq[0] = 2;
            sums[esc] = sums[esc].wrapping_add(2);
        }
        self.u[0] = sums[0] as u16;
        for k in 1..16 {
            self.u[k] = self.u[k - 1].wrapping_add(sums[k] as u16);
        }
    }

    /// 0x20bb40
    fn decode(&mut self, d: &mut Decoder) -> Sym {
        if self.u[0xf] > 0x3fff {
            self.rescale();
        }
        let total = self.u[0xf] as u32;
        let x = d.target(total);
        let (slot, start) = self.lookup(x);
        let f = self.freq[slot];
        d.update(start, f as u32, (self.u[0xf] as u32).wrapping_sub(1));
        self.freq[slot] = f.wrapping_add(1);
        if slot == 0 {
            self.u[0x10] = self.u[0x10].wrapping_add(1);
            let c = self.u[0x10];
            self.add(c as u32, 0x20002);
            if c == self.u[0x16] {
                let f0 = self.freq[0] as u32;
                self.add(0, (0u32.wrapping_sub(f0).wrapping_sub(1)) << 16 | (0u32.wrapping_sub(f0) & 0xffff));
            }
            Sym::New(c as usize)
        } else {
            Sym::Val(self.vals[slot])
        }
    }

    /// A symbol, a new one taking its value evenly from 0..range.
    fn symbol(&mut self, d: &mut Decoder, range: u32) -> u32 {
        match self.decode(d) {
            Sym::Val(v) => v as u32,
            Sym::New(slot) => {
                let v = d.uniform(range);
                self.vals[slot] = v as u16;
                v
            }
        }
    }
}

/// One run's models and counters (0x205550's state).
struct Run {
    lit_range: u32,
    dist_max: u32,
    low_range: u32,
    decoded: u32,
    prev: u32,
    lit: Model,
    lens: Vec<Model>,
    low: Model,
    high: Model,
}

impl Run {
    fn new(p: [u32; 3]) -> Run {
        let lit_range = p[0] & 0x1ff;
        let dist_max = p[0] >> 9;
        let low_range = if dist_max > 3 { 4 } else { dist_max };
        let lit = Model::new(p[1] & 0x1ff);
        let mut lens = Vec::with_capacity(65);
        let mut n = 0;
        for c in 0..4u32 {
            n = (p[2] >> ((3 - c) * 8)) & 0xff;
            for _ in 0..16 {
                lens.push(Model::new(n));
            }
        }
        lens.push(Model::new(n));
        Run {
            lit_range,
            dist_max,
            low_range,
            decoded: 0,
            prev: 0,
            lit,
            lens,
            low: Model::new(low_range),
            high: Model::new(p[1] >> 9),
        }
    }

    /// 0x205a10: one token into `out`; the number of bytes it wrote.
    fn token(&mut self, d: &mut Decoder, out: &mut Vec<u8>) -> u32 {
        let sym = self.lens[self.prev as usize].symbol(d, 0x41);
        self.prev = sym;
        if sym == 0 {
            let v = self.lit.symbol(d, self.lit_range);
            out.push(v as u8);
            self.decoded = self.decoded.wrapping_add(1);
            return 1;
        }
        let len = if sym < 0x3d { sym + 1 } else { LONG_LEN[(sym - 0x3d) as usize] };
        let lo = self.low.symbol(d, self.low_range);
        let reach = self.decoded.min(self.dist_max);
        let hi = self.high.symbol(d, (reach >> 2) + 1);
        self.decoded = self.decoded.wrapping_add(len);
        let dist = (hi * 4 + lo + 1) as usize;
        let from = out.len().wrapping_sub(dist);
        for k in 0..len as usize {
            let b = out.get(from.wrapping_add(k)).copied().unwrap_or(0);
            out.push(b);
        }
        len
    }
}

/// A format-1 section: `src` its stored bytes, `stops` its First16Bit, First8Bit and expanded size.
pub fn decompress(src: &[u8], stops: [u32; 3]) -> Result<Vec<u8>, String> {
    if src.len() < 40 {
        return Err("Oodle0 section shorter than its header".into());
    }
    let w = |i: usize| u32::from_le_bytes([src[4 * i], src[4 * i + 1], src[4 * i + 2], src[4 * i + 3]]);
    let first = w(9);
    let r = first & 0x7fff_ffff;
    let mut code = 0u32;
    for k in (0..7).map(|k| k * 4) {
        // the low 28 bits reversed, a nibble at a time, then the next 3 (0x205c30's start-up)
        code = code << 4 | rev4(r >> k);
    }
    code = code << 3 | rev3(r >> 28);
    let mut d = Decoder {
        src,
        word: 10,
        bits: first >> 31,
        nbits: 1,
        high: 0x7fff_ffff,
        low: 0,
        code,
    };
    let expanded = stops[2] as usize;
    let mut out = Vec::with_capacity(expanded + 1024);
    for seg in 0..3 {
        let mut run = Run::new([w(3 * seg), w(3 * seg + 1), w(3 * seg + 2)]);
        while (out.len() as u64) < stops[seg] as u64 {
            if run.token(&mut d, &mut out) == 0 {
                return Err("Oodle0: empty token".into());
            }
            if out.len() > expanded + 4096 {
                return Err("Oodle0: output past the expanded size".into());
            }
        }
    }
    out.resize(expanded, 0);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reversal_tables_are_the_exes() {
        // 0x2360340 and 0x235fd38 as the exe carries them
        let r4: Vec<u32> = (0..16).map(rev4).collect();
        assert_eq!(r4, [0, 8, 4, 12, 2, 10, 6, 14, 1, 9, 5, 13, 3, 11, 7, 15]);
        let r3: Vec<u32> = (0..8).map(rev3).collect();
        assert_eq!(r3, [0, 4, 2, 6, 1, 5, 3, 7]);
    }
}
