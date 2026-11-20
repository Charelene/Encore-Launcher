//! Granny's Oodle1 decompressor (section format 2, what FH2's and FH3's driver animations use), as the Granny
//! 2.9.20.1 runtime inside Forza Horizon 2's exe (forza_durango_release_final.exe 1.0.0.64,
//! `granny_oodle1_compression.cpp`) runs it. Reimplemented from the decompiled functions of FH2MP's Ghidra export
//! of that exe (and their disassembly where the decompiler dropped call arguments); nothing of RAD's code is copied:
//!
//!   0x1f6eb0  Oodle1 decompress: the stored bytes zero-padded to a multiple of 4, three parameter blocks of 12
//!             bytes, then a byte-wise range-coded stream from byte 0x24; three runs as in Oodle0
//!   0x20a600  the models of one run: four literal models (picked by the output address's low two bits), 65
//!             match-length models (by the previous length symbol), a distance's low two bits, its high bits
//!             (from bit 10) and, per high value, its middle bits; the model sizes and their rebuild thresholds come
//!             from the parameter block (0x20bc30's two arguments, read from the disassembly: range - 1 and the
//!             most symbols)
//!   0x20a910  one token: a length symbol, then a literal or a match (length, distance)
//!   0x20bf30  one symbol: the cumulative ranges rebuilt once the weight passes the threshold (0x20be90; the
//!             weights halved and rare symbols dropped first once the threshold reached its cap, 0x20bd30), the
//!             range found by a binary search with the step table it sets up, escape (slot 0) bringing in a new
//!             symbol or, by one coded bit, a symbol past the built ranges
//!   0x20ac00  the decoder's 14-bit target; 0x20ab30 a value spread evenly over a range; 0x20ac90 one bit. Each
//!             first takes in bytes while the range is 2^23 or less, 7 bits of a byte and the carry of its low bit.
//!
//! The long match lengths (symbols 61..64) are the table at 0x2360214 + 4 * symbol: 128, 192, 256, 512.
//! Proven byte-identical against the exe's own decompressor run under emulation (tools/gr2unpack.c) on every .gr2
//! the build reads: `fh2driver gr2-compare`.

const LONG_LEN: [u32; 4] = [128, 192, 256, 512];

/// The range decoder (numerator, range, its 14-bit unit, the byte pointer and the carried low bit).
struct Decoder<'a> {
    src: &'a [u8],
    at: usize,
    numer: u32,
    denom: u32,
    next: u32,
    bit: u32,
}

impl Decoder<'_> {
    fn renorm(&mut self) {
        while self.denom < 0x80_0001 {
            let b = self.src.get(self.at).copied().unwrap_or(0) as u32;
            self.at += 1;
            self.denom <<= 8;
            self.numer = (self.bit.wrapping_add(self.numer.wrapping_mul(2))).wrapping_mul(0x80) | (b >> 1);
            self.bit = b & 1;
        }
    }

    /// 0x20ab30
    fn uniform(&mut self, range: u32) -> u32 {
        self.renorm();
        let q = (self.denom as u64 / range as u64) as u32;
        let mut v = (self.numer as u64 / q as u64) as u32;
        if range <= v {
            v = range - 1;
        }
        let t = v.wrapping_mul(q);
        self.numer = self.numer.wrapping_sub(t);
        if v + 1 < range {
            self.denom = q;
        } else {
            self.denom = self.denom.wrapping_sub(t);
        }
        v
    }

    /// 0x20ac00
    fn target(&mut self) -> u32 {
        self.renorm();
        self.next = self.denom >> 14;
        let v = (self.numer as u64 / self.next as u64) as u32;
        v.min(0x3fff)
    }

    /// 0x20ac90
    fn bit(&mut self) -> u32 {
        self.renorm();
        let q = self.denom >> 1;
        let mut v = self.numer / q;
        if v > 1 {
            v = 1;
        }
        self.numer = self.numer.wrapping_sub(v.wrapping_mul(q));
        if v + 1 < 2 {
            self.denom = q;
        } else {
            self.denom = self.denom.wrapping_sub(v.wrapping_mul(q));
        }
        v
    }
}

/// One adaptive model, laid out as the exe keeps it: `h` its header as 16-bit words (0 the weight, 1 the rebuild
/// threshold, 2 its cap, 3 its step, 4 the rescale threshold, 5 symbols, 6 symbols in the built ranges, 7 the most
/// symbols; from 0x10 the search table as 32-bit words; from 0x2c the cumulative ranges, offset by 0x8000), then a
/// weight and a value per slot.
struct Model {
    h: Vec<u16>,
    w: Vec<u16>,
    v: Vec<u16>,
}

enum Sym {
    Val(u16),
    New(usize),
}

impl Model {
    /// 0x20bc30 (`span` its third argument, a value range less one; `max` the most symbols).
    fn new(span: u32, max: u32) -> Model {
        let slots = ((max.wrapping_add(5)) & !3) as usize;
        let mut m = Model {
            h: vec![0; 0x34 + slots],
            w: vec![0; slots],
            v: vec![0; slots],
        };
        m.h[0] = 4;
        m.h[7] = max as u16;
        m.h[0x2c] = 0x8000;
        for k in 1..=5 {
            m.h[0x2c + k] = 0xc000;
        }
        m.w[0] = 4;
        m.h[3] = 4;
        m.h[1] = 8;
        let a = span.wrapping_shl(5);
        let mut thr = 0x100u32;
        if a > 0xff {
            thr = if a > 0x3b38 { 0x3b38 } else { a };
        }
        m.h[4] = thr as u16;
        let b = span.wrapping_mul(2);
        let mut cap = 0x80u32;
        if b > 0x7f {
            let c = ((thr & 0xffff) >> 1).wrapping_sub(0x20);
            cap = if c <= b { c } else { b };
        }
        m.h[2] = cap as u16;
        m
    }

    fn s(&self, k: usize) -> u32 {
        self.h[0x10 + 2 * k] as u32 | (self.h[0x11 + 2 * k] as u32) << 16
    }

    fn set_s(&mut self, k: usize, v: u32) {
        self.h[0x10 + 2 * k] = v as u16;
        self.h[0x11 + 2 * k] = (v >> 16) as u16;
    }

    fn r(&self, i: i64) -> u16 {
        self.h.get((0x2c + i) as usize).copied().unwrap_or(0)
    }

    /// 0x20bd30
    fn rescale(&mut self) {
        self.w[0] >>= 1;
        self.h[0] = self.w[0];
        let mut best_i = u32::MAX;
        let mut best_w = 0u16;
        let mut i = 1u32;
        if self.h[5] != 0 {
            'outer: loop {
                let s = i as usize;
                while self.w[s] < 2 {
                    let last = self.h[5] as usize;
                    if last as u32 <= i {
                        self.w[s] = 0;
                        self.h[5] = self.h[5].wrapping_sub(1);
                        break 'outer;
                    }
                    self.w[s] = self.w[last];
                    self.w[last] = 0;
                    self.v[s] = self.v[last];
                    self.h[5] = self.h[5].wrapping_sub(1);
                }
                self.w[s] >>= 1;
                self.h[0] = self.h[0].wrapping_add(self.w[s]);
                if best_w < self.w[s] {
                    best_i = i;
                    best_w = self.w[s];
                }
                i += 1;
                if i > self.h[5] as u32 {
                    break;
                }
            }
            let count = self.h[5] as u32;
            if best_w != 0 && count != 0 && best_i != count {
                self.w.swap(count as usize, best_i as usize);
                self.v.swap(count as usize, best_i as usize);
            }
        }
        if self.h[5] != self.h[7] && self.w[0] == 0 {
            self.w[0] = 1;
            self.h[0] = self.h[0].wrapping_add(1);
        }
    }

    /// 0x20be90
    fn rebuild(&mut self) {
        let scale = (0x20000u64 / (self.h[0] as i32 as i64 as u64)) as u32;
        self.h[0x2c] = 0x8000;
        let mut acc = ((self.w[0] as u32).wrapping_mul(scale) >> 3).wrapping_add(0x8000);
        self.h[0x2d] = acc as u16;
        let mut k = 1u32;
        if self.h[5] != 0 {
            loop {
                let k2 = k + 1;
                acc = acc.wrapping_add((self.w[k as usize] as u32).wrapping_mul(scale) >> 3);
                self.h[0x2c + k2 as usize] = acc as u16;
                k = k2;
                if k2 > self.h[5] as u32 {
                    break;
                }
            }
        }
        if (self.h[2] as u32) < (self.h[3] as u32) * 2 {
            self.h[1] = self.h[2].wrapping_add(self.h[0]);
        } else {
            self.h[3] = ((self.h[3] as u32) * 2) as u16;
            self.h[1] = self.h[0].wrapping_add(self.h[3]);
        }
        self.h[6] = self.h[5];
        let c = self.h[5] as usize;
        self.h[0x2d + c] = 0xc000;
    }

    /// 0x20bf30
    fn decode(&mut self, d: &mut Decoder) -> Sym {
        if self.h[1] <= self.h[0] {
            if self.h[4] <= self.h[1] {
                self.rescale();
            }
            self.rebuild();
            let b = self.h[6] as usize;
            for k in 2..=6 {
                self.h[0x2c + b + k] = 0xc000;
            }
            let mut n = self.h[6] as u32 + 1;
            let mut k = 0usize;
            let last;
            loop {
                n = (n + 1) >> 1;
                self.set_s(k, n);
                let done = n <= 4;
                if done {
                    last = k;
                    break;
                }
                k += 1;
            }
            if last != 0 {
                let moved: Vec<u32> = (1..=last).map(|j| self.s(j)).collect();
                for (j, v) in moved.into_iter().enumerate() {
                    self.set_s(0xe - last + j, v);
                }
            }
            let first = self.s(0);
            self.set_s(0, last as u32);
            self.set_s(1, first);
        }
        let t = (d.target() as u16).wrapping_add(0x8000);
        let mut i = self.s(1) as i32 as i64;
        let levels = self.s(0) as usize;
        if (1..=0xb).contains(&levels) {
            for k in (0xe - levels)..0xe {
                let step = self.s(k) as i32 as i64;
                if t < self.r(i) { i -= step } else { i += step }
            }
        }
        if t < self.r(i) {
            i -= 2
        } else {
            i += 2
        }
        if t < self.r(i) {
            if t < self.r(i - 1) { i -= 2 } else { i -= 1 }
        } else if self.r(i + 1) <= t {
            i += 1;
        }
        let lo = self.r(i) as i32;
        let size = self.r(i + 1) as i32 - lo;
        let start = lo - 0x8000;
        let take = d.next.wrapping_mul(start as u32);
        d.numer = d.numer.wrapping_sub(take);
        if ((start + size) as u32) < 0x4000 {
            d.denom = d.next.wrapping_mul(size as u32);
        } else {
            d.denom = d.denom.wrapping_sub(take);
        }
        let slot = i.max(0) as usize;
        self.w[slot] = self.w[slot].wrapping_add(1);
        self.h[0] = self.h[0].wrapping_add(1);
        if i < 1 {
            let count = self.h[5] as u32;
            let built = self.h[6] as u32;
            if count != built && d.bit() != 0 {
                let k = d.uniform(count.wrapping_sub(built));
                let s = (k + 1 + built) as usize;
                self.w[s] = self.w[s].wrapping_add(2);
                self.h[0] = self.h[0].wrapping_add(2);
                return Sym::Val(self.v[s]);
            }
            self.h[5] = (count + 1) as u16;
            let s = self.h[5] as usize;
            self.w[s] = self.w[s].wrapping_add(2);
            self.h[0] = self.h[0].wrapping_add(2);
            if self.h[5] == self.h[7] {
                self.h[0] = self.h[0].wrapping_sub(self.w[0]);
                self.w[0] = 0;
            }
            return Sym::New(s);
        }
        Sym::Val(self.v[slot])
    }

    fn symbol(&mut self, d: &mut Decoder, range: u32) -> u32 {
        match self.decode(d) {
            Sym::Val(v) => v as u32,
            Sym::New(s) => {
                let v = d.uniform(range);
                self.v[s] = v as u16;
                v
            }
        }
    }
}

/// 0x20a600's state.
struct Run {
    lit_range: u32,
    dist_max: u32,
    low_max: u32,
    decoded: u32,
    prev: u32,
    lits: Vec<Model>,
    lens: Vec<Model>,
    low: Model,
    high: Model,
    mids: Vec<Model>,
}

impl Run {
    fn new(p: [u32; 3]) -> Run {
        let lit_range = p[0] & 0x1ff;
        let dist_max = p[0] >> 9;
        let low_max = if dist_max < 4 { dist_max + 1 } else { 4 };
        let mid_max = if (dist_max >> 2) < 0x100 { (dist_max >> 2) + 1 } else { 0x100 };
        let high_max = (dist_max >> 10) + 1;
        let lits = (0..4).map(|_| Model::new(lit_range.wrapping_sub(1), p[1] & 0x1ff)).collect();
        let mut lens = Vec::with_capacity(65);
        let mut n = 0;
        for c in 0..4u32 {
            n = (p[2] >> ((3 - c) * 8)) & 0xff;
            for _ in 0..16 {
                lens.push(Model::new(64, n));
            }
        }
        lens.push(Model::new(64, n));
        let mids = (0..high_max).map(|_| Model::new(mid_max.wrapping_sub(1), mid_max)).collect();
        Run {
            lit_range,
            dist_max,
            low_max,
            decoded: 0,
            prev: 0,
            lits,
            lens,
            low: Model::new(low_max.wrapping_sub(1), low_max),
            high: Model::new(high_max.wrapping_sub(1), (p[1] >> 19) + 1),
            mids,
        }
    }

    /// 0x20a910
    fn token(&mut self, d: &mut Decoder, out: &mut Vec<u8>) -> Result<u32, String> {
        let sym = self.lens[self.prev as usize].symbol(d, 0x41);
        self.prev = sym;
        if sym == 0 {
            let m = out.len() & 3;
            let v = self.lits[m].symbol(d, self.lit_range);
            out.push(v as u8);
            self.decoded = self.decoded.wrapping_add(1);
            return Ok(1);
        }
        let reach = self.decoded.min(self.dist_max);
        let len = if sym < 0x3d {
            sym + 1
        } else {
            LONG_LEN.get((sym - 0x3d) as usize).copied().ok_or("Oodle1: length symbol past 64")?
        };
        let lo = self.low.symbol(d, self.low_max);
        let hi = self.high.symbol(d, (reach >> 10) + 1);
        let mid_range = if reach < 0x400 { (reach >> 2) + 1 } else { 0x100 };
        let mid = self
            .mids
            .get_mut(hi as usize)
            .ok_or("Oodle1: distance past the window")?
            .symbol(d, mid_range);
        self.decoded = self.decoded.wrapping_add(len);
        let dist = ((hi << 10) + lo + 1 + mid * 4) as usize;
        let from = out.len().checked_sub(dist).ok_or("Oodle1: match before the start")?;
        for k in 0..len as usize {
            let b = out[from + k];
            out.push(b);
        }
        Ok(len)
    }
}

/// A format-2 section: `src` its stored bytes, `stops` its First16Bit, First8Bit and expanded size.
pub fn decompress(src: &[u8], stops: [u32; 3]) -> Result<Vec<u8>, String> {
    if src.len() < 0x25 {
        return Err("Oodle1 section shorter than its header".into());
    }
    let mut padded = src.to_vec();
    padded.resize((src.len() + 3) & !3, 0);
    let w = |i: usize| u32::from_le_bytes([padded[4 * i], padded[4 * i + 1], padded[4 * i + 2], padded[4 * i + 3]]);
    let b0 = padded[0x24] as u32;
    let mut d = Decoder {
        src: &padded,
        at: 0x25,
        numer: b0 >> 1,
        denom: 0x80,
        next: 0,
        bit: b0 & 1,
    };
    let expanded = stops[2] as usize;
    let mut out = Vec::with_capacity(expanded + 1024);
    for seg in 0..3 {
        let mut run = Run::new([w(3 * seg), w(3 * seg + 1), w(3 * seg + 2)]);
        while (out.len() as u64) < stops[seg] as u64 {
            run.token(&mut d, &mut out)?;
            if out.len() > expanded + 4096 {
                return Err("Oodle1: output past the expanded size".into());
            }
        }
    }
    out.resize(expanded, 0);
    Ok(out)
}
