//! XAM's random avatars: XamAvatarGetMetadataRandom (export ordinal 1515 of xam.xex, dashboard 2.0.17559), which the
//! Avatar Editor's start screen calls for its lineup.
//!
//! The export (0x81675258) posts message 0x600010 to XAM's avatar app; its handler (0x81964f30 -> 0x8196b5c8) reaches
//! the asset pack object's +0x34 (0x8197d710), then the TOC object's +0x34 (0x8197c538), which runs the generator
//! (0x8197ff28) in batches of at most 100 avatars. The generator's tables are built once from AvatarAssetPack.toc
//! (0x8197ee48, 0x8197ef08); everything else is read here from XAM's own image at the addresses its code uses.
//!
//! Its randomness is XeCryptRandom, the kernel's CSPRNG, which cannot be seeded: the distributions are XAM's, the
//! draws are the OS RNG's (`os_random`).

use crate::toc::Toc;

/// XAM's image base (xam.xex.image is its memory image).
const XAM_BASE: u32 = 0x815f_0000;

/// The component table (0x816343c0): 25 x {u32 mask, u8 percent male, u8 percent female, u16 0}.
const CATS: u32 = 0x8163_43c0;
/// Body size steps: {table, count} pairs (0x81634600) for height (0x81981318) and width (0x81981340).
const SIZES: u32 = 0x8163_4600;
/// The tone tables: {table, count} pairs, all colours (0x81634ab8, read by 0x819813c8) and the subsets the
/// generator prefers when present (0x81634b00, 0x81981408).
const TONES_ALL: u32 = 0x8163_4ab8;
const TONES_RANDOM: u32 = 0x8163_4b00;
/// 0x81981448, hair from the skin: the byte jump table indexed by the skin's place in the full skin table, and the
/// hair list each of its targets draws from (count, table), as the switch's cases load them; any other place
/// draws from the default list.
const HAIR_JUMP: u32 = 0x8163_4b48;
const HAIR_CASES: [(u8, u32, u32); 5] = [
    (0x00, 17, 0x8163_4778),
    (0x14, 24, 0x8163_47e0),
    (0x28, 11, 0x8163_46f4),
    (0x3c, 9, 0x8163_47bc),
    (0x50, 21, 0x8163_4840),
];
const HAIR_DEFAULT: (u32, u32) = (22, 0x8163_4720);

/// The editor's basic outfit slots at 0x300 by component (0x816331a0): shoes, bottoms, top, hair.
const BASIC: [u16; 4] = [0x20, 0x10, 0x08, 0x04];
/// The shapes (0x8197f520): manifest slot at 0x0c + 16 slot, component.
const SHAPES: [(usize, u32); 3] = [(0, 0x10_0000), (1, 0x8_0000), (2, 0x20_0000)];
/// The face entries (0x8197f708): slot at 0x3c + 32 slot, component, in the order written.
const FACE: [(usize, u32); 6] = [(1, 0x2000), (2, 0x4000), (0, 0x8000), (3, 0x1_0000), (5, 0x2_0000), (4, 0x4_0000)];
/// The two stock bodies `refill_basic` (0x8196d0b8) knows: male (0x81632e68) and female (0x81632e78).
const BODY_IDS: [[u8; 16]; 2] = [
    [0, 0, 0, 2, 0, 0, 0, 1, 0xc1, 0xc8, 0xf1, 0x09, 0xa1, 0x9c, 0xb2, 0xe0],
    [0, 0, 0, 2, 0, 1, 0, 2, 0xc1, 0xc8, 0xf1, 0x09, 0xa1, 0x9c, 0xb2, 0xe0],
];
const SIZE: usize = 1000;
const NONE: u16 = 0xffff;

fn be32(d: &[u8], o: usize) -> u32 {
    u32::from_be_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}

/// A uniform u32 from the OS's cryptographic RNG (XAM draws from XeCryptRandom).
pub fn os_random() -> u32 {
    let mut b = [0u8; 4];
    #[cfg(windows)]
    {
        #[link(name = "bcrypt")]
        extern "system" {
            fn BCryptGenRandom(alg: *mut core::ffi::c_void, buf: *mut u8, len: u32, flags: u32) -> i32;
        }
        // BCRYPT_USE_SYSTEM_PREFERRED_RNG
        unsafe { BCryptGenRandom(core::ptr::null_mut(), b.as_mut_ptr(), 4, 2) };
    }
    #[cfg(not(windows))]
    {
        use std::io::Read;
        let _ = std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b));
    }
    u32::from_be_bytes(b)
}

/// 0x8197e9f8: floor(u * 2^-32 * n) in doubles, which is exactly (u * n) >> 32 for these n.
fn rand(rng: &mut dyn FnMut() -> u32, n: u32) -> u32 {
    ((rng() as u64 * n as u64) >> 32) as u32
}

/// XAM's tables, read from its image (or from the avatar pack's tables/random.json, which `pack::cut` writes from them).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Tables {
    cats: Vec<(u32, [u8; 2])>,
    height: Vec<f32>,
    width: Vec<f32>,
    /// Per tone: the table the generator uses (the random subset if there is one, else all colours).
    tones: Vec<Vec<u32>>,
    skin_all: Vec<u32>,
    jump: Vec<u8>,
    hair: Vec<(u8, Vec<u32>)>,
    hair_default: Vec<u32>,
}

impl Tables {
    pub fn read(img: &[u8]) -> Result<Tables, String> {
        let at = |a: u32| -> Result<usize, String> {
            let o = a.checked_sub(XAM_BASE).ok_or_else(|| format!("{a:08x} is below XAM's image"))? as usize;
            if o + 4 > img.len() {
                return Err(format!("XAM image too short for {a:08x}"));
            }
            Ok(o)
        };
        let word = |a: u32| -> Result<u32, String> { Ok(be32(img, at(a)?)) };
        let words = |a: u32, n: u32| -> Result<Vec<u32>, String> { (0..n).map(|k| word(a + 4 * k)).collect() };
        let pair = |a: u32| -> Result<Vec<u32>, String> {
            let (t, n) = (word(a)?, word(a + 4)?);
            if t == 0 {
                Ok(Vec::new())
            } else {
                words(t, n)
            }
        };
        let mut cats = Vec::new();
        for k in 0..25 {
            let (m, p) = (word(CATS + 8 * k)?, word(CATS + 8 * k + 4)?);
            cats.push((m, [(p >> 24) as u8, (p >> 16) as u8]));
        }
        let f = |v: Vec<u32>| v.into_iter().map(f32::from_bits).collect::<Vec<f32>>();
        let height = f(pair(SIZES)?);
        let width = f(pair(SIZES + 8)?);
        let mut tones = Vec::new();
        for k in 0..9 {
            let r = pair(TONES_RANDOM + 8 * k)?;
            tones.push(if r.is_empty() { pair(TONES_ALL + 8 * k)? } else { r });
        }
        let skin_all = pair(TONES_ALL)?;
        let jump = (0..18).map(|k| at(HAIR_JUMP + k).map(|o| img[o])).collect::<Result<Vec<u8>, String>>()?;
        let mut hair = Vec::new();
        for &(target, n, t) in &HAIR_CASES {
            hair.push((target, words(t, n)?));
        }
        let hair_default = words(HAIR_DEFAULT.1, HAIR_DEFAULT.0)?;
        Ok(Tables {
            cats,
            height,
            width,
            tones,
            skin_all,
            jump,
            hair,
            hair_default,
        })
    }
}

/// A pool drawn without repeats until it runs out (0x8197fa98, 0x8197fbe0): every `size` consecutive draws are a
/// random permutation of 0..size.
struct Pool {
    used: Vec<bool>,
}

impl Pool {
    fn new(size: usize) -> Pool {
        Pool { used: vec![false; size] }
    }
    fn draw(&mut self, rng: &mut dyn FnMut() -> u32) -> u32 {
        let size = self.used.len() as u32;
        let mut avail = self.used.iter().filter(|u| !**u).count() as u32;
        if avail == 0 {
            self.used.fill(false);
            avail = size;
        }
        let mut r = rand(rng, avail);
        let mut i = 0;
        while i < size {
            if !self.used[i as usize] {
                if r == 0 {
                    break;
                }
                r -= 1;
            }
            i += 1;
        }
        if i < size {
            self.used[i as usize] = true;
        }
        i
    }
}

/// A pack record the generator can give (0x8197ef08): its component bit and record bytes 4 (the body type in the
/// asset id), 5 (the body types it is given to) and 7 (colour variants in the high nibble).
#[derive(Clone, Copy)]
struct Rec {
    cat: u8,
    b4: u8,
    b5: u8,
    b7: u8,
}

pub struct Generator {
    tables: Tables,
    recs: Vec<Option<Rec>>,
    /// The "used in this batch" bitset's size: min(records, 2000).
    used_size: usize,
}

impl Generator {
    /// The generator's tables for a pack (0x8197ee48, 0x8197ef08): a record is given out when byte 6 has bit 0 set
    /// and bit 1 clear and its component mask is exactly one bit, 25 or under.
    pub fn new(xam_image: &[u8], t: &Toc) -> Result<Generator, String> {
        Ok(Generator::with_tables(Tables::read(xam_image)?, t))
    }

    /// The generator over XAM's tables read before (`Tables::read`, or the avatar pack's tables/random.json).
    pub fn with_tables(tables: Tables, t: &Toc) -> Generator {
        let n = t.count.min(2000);
        let recs = (0..n)
            .map(|i| {
                let r = t.rec(i).raw;
                if r[6] & 3 != 1 {
                    return None;
                }
                let flags = be32(r, 0);
                let bit = flags.trailing_zeros();
                (flags != 0 && bit <= 25 && flags & !(1 << bit) == 0).then_some(Rec {
                    cat: bit as u8,
                    b4: r[4],
                    b5: r[5],
                    b7: r[7],
                })
            })
            .collect();
        Generator { tables, recs, used_size: n }
    }

    /// `count` avatars for a body type mask (1 male, 2 female, 3 either), in batches of 100 as 0x8197c538 makes them.
    pub fn generate(&self, t: &Toc, mask: u8, count: usize, rng: &mut dyn FnMut() -> u32) -> Result<Vec<Vec<u8>>, String> {
        let mut out = Vec::with_capacity(count);
        let mut left = count;
        loop {
            let n = left.min(100);
            out.extend(self.batch(t, mask, n, rng)?);
            left -= n;
            if left == 0 {
                return Ok(out);
            }
        }
    }

    /// One batch (0x8197ff28).
    fn batch(&self, t: &Toc, mask: u8, count: usize, rng: &mut dyn FnMut() -> u32) -> Result<Vec<Vec<u8>>, String> {
        if mask & 0xfc != 0 || count > 100 {
            return Err("invalid argument (0x80070057)".into());
        }
        if mask == 0 {
            // The console traps here (the divide-by-zero guard in 0x8197f048).
            return Err("no body type".into());
        }
        let tb = &self.tables;
        // Body size steps and tone indices, without repeats within the batch.
        let mut h = Pool::new(tb.height.len().min(5));
        let mut w = Pool::new(tb.width.len().min(5));
        let height: Vec<u32> = (0..count).map(|_| h.draw(rng)).collect();
        let width: Vec<u32> = (0..count).map(|_| w.draw(rng)).collect();
        let mut tone_idx = vec![vec![0u32; count]; 9];
        for (k, ti) in tone_idx.iter_mut().enumerate() {
            let mut p = Pool::new(tb.tones[k].len().min(27));
            for v in ti.iter_mut() {
                *v = p.draw(rng);
            }
        }
        // 0x8197f048: the count split between the allowed body types, all males first.
        let nb = (mask & 3).count_ones();
        let mut per = [0u32; 2];
        let mut rem = count as u32;
        let base = (count as u32 >> 1) / nb;
        if base != 0 {
            for b in 0..2 {
                if mask & (1 << b) != 0 {
                    per[b] = base;
                    rem -= base;
                }
            }
        }
        let mut left = nb;
        for b in 0..2 {
            if mask & (1 << b) == 0 {
                continue;
            }
            left -= 1;
            if left == 0 {
                per[b] += rem;
                break;
            }
            let x = rand(rng, rem + 1);
            rem -= x;
            per[b] += x;
        }
        let body: Vec<usize> = (0..2).flat_map(|b| std::iter::repeat_n(b, per[b] as usize)).collect();
        // 0x8197ea70: the components each avatar gets, one XeCryptRandom draw per table entry.
        let mut required = [0u32; 2];
        for (bt, r) in required.iter_mut().enumerate() {
            for &(m, p) in &tb.cats {
                if p[bt] == 100 {
                    *r |= m;
                }
            }
        }
        let cmask: Vec<u32> = body
            .iter()
            .map(|&bt| {
                let mut m = 0;
                for &(c, p) in &tb.cats {
                    let u = rng();
                    if u as f64 * (1.0 / 4_294_967_296.0) < p[bt] as f64 * 0.01 {
                        m |= c;
                    }
                }
                m
            })
            .collect();
        // 0x8197fdd8 / 0x8197f1d0: a record for every component bit and every avatar, without repeats in the batch.
        let mut used = vec![false; self.used_size];
        let mut choice = vec![vec![NONE; count]; 25];
        for cat in 0..25u8 {
            for i in 0..count {
                let bm = 1u8 << body[i];
                let elig = |idx: usize| self.recs[idx].is_some_and(|r| r.cat == cat && r.b5 & bm != 0);
                let mut n = (0..self.recs.len()).filter(|&idx| elig(idx) && !used[idx]).count() as u32;
                if n == 0 {
                    for idx in (0..self.recs.len()).filter(|&idx| elig(idx)) {
                        used[idx] = false;
                        n += 1;
                    }
                    if n == 0 {
                        continue;
                    }
                }
                let mut r = rand(rng, n);
                for idx in 0..self.recs.len() {
                    if elig(idx) && !used[idx] {
                        if r == 0 {
                            used[idx] = true;
                            choice[cat as usize][i] = idx as u16;
                            break;
                        }
                        r -= 1;
                    }
                }
            }
        }
        // 0x8197fbe0: the output order.
        let mut order = Pool::new(count.min(100));
        let slot: Vec<u32> = (0..count).map(|_| order.draw(rng)).collect();
        let mut out = vec![vec![0u8; SIZE]; count];
        for i in 0..count {
            let s = slot[i] as usize;
            let m = self.write(t, &mut out[s], i, cmask[i], height[i], width[i], &tone_idx, &choice, rng)?;
            if m & required[body[i]] != required[body[i]] {
                return Err("a required component was not written (0x8000FFFF)".into());
            }
        }
        Ok(out)
    }

    /// 0x8197e240: the stock asset id of a record.
    fn id(&self, t: &Toc, idx: usize) -> [u8; 16] {
        let r = self.recs[idx].expect("an eligible record");
        let mut id = [0u8; 16];
        id[0..4].copy_from_slice(&(1u32 << r.cat).to_be_bytes());
        id[4..6].copy_from_slice(&(idx as u16).to_be_bytes());
        id[7] = r.b4;
        // The pack's id tail (TOC header 0x10) with its top nibble made C.
        let tail = u64::from_be_bytes(t.d[0x10..0x18].try_into().unwrap()) & 0x0fff_ffff_ffff_ffff | 0xc000_0000_0000_0000;
        id[8..16].copy_from_slice(&tail.to_be_bytes());
        id
    }

    /// One avatar's manifest (0x8197fe48); returns the components written.
    #[allow(clippy::too_many_arguments)]
    fn write(
        &self,
        t: &Toc,
        m: &mut [u8],
        i: usize,
        cmask: u32,
        height: u32,
        width: u32,
        tone_idx: &[Vec<u32>],
        choice: &[Vec<u16>],
        rng: &mut dyn FnMut() -> u32,
    ) -> Result<u32, String> {
        let tb = &self.tables;
        let mut done = 0u32;
        let chosen = |c: u32| -> Option<usize> {
            if cmask & c == 0 {
                return None;
            }
            let idx = choice[c.trailing_zeros() as usize][i];
            (idx != NONE).then_some(idx as usize)
        };
        // 0x8197ebb0: height at 0x08, width at 0x04; a step past the table is 1.0.
        let step = |v: &[f32], k: u32| v.get(k as usize).copied().unwrap_or(1.0);
        m[0x08..0x0c].copy_from_slice(&step(&tb.height, height).to_bits().to_be_bytes());
        m[0x04..0x08].copy_from_slice(&step(&tb.width, width).to_bits().to_be_bytes());
        // 0x8197f520: chin, nose, ears.
        for &(s, c) in &SHAPES {
            if let Some(idx) = chosen(c) {
                let o = 0x0c + 16 * s;
                m[o..o + 16].copy_from_slice(&self.id(t, idx));
                done |= c;
            }
        }
        // 0x8197f708: face entries, the id and f32 1.0.
        for &(s, c) in &FACE {
            if let Some(idx) = chosen(c) {
                let o = 0x3c + 32 * s;
                m[o..o + 32].fill(0);
                m[o..o + 16].copy_from_slice(&self.id(t, idx));
                m[o + 16..o + 20].copy_from_slice(&1.0f32.to_bits().to_be_bytes());
                done |= c;
            }
        }
        // 0x8197ece8: the tones, in the order written.
        let tone = |k: usize| tb.tones[k].get(tone_idx[k][i] as usize).copied().unwrap_or(0);
        let set = |m: &mut [u8], k: usize, v: u32| m[0xfc + 4 * k..0x100 + 4 * k].copy_from_slice(&v.to_be_bytes());
        let skin = tone(0);
        set(m, 0, skin);
        let hair = self.hair_for(skin, rng);
        set(m, 1, hair);
        set(m, 3, tone(3));
        set(m, 5, tone(5));
        set(m, 2, tone(2));
        let feature = tone(7);
        set(m, 7, feature);
        set(m, 8, feature);
        set(m, 4, hair);
        set(m, 6, hair);
        // 0x8197fa20: head, body and worn items, bits 0..12 in order.
        for bit in 0..13 {
            let c = 1u32 << bit;
            let Some(idx) = chosen(c) else { continue };
            let mut e = [0u8; 32];
            e[0..16].copy_from_slice(&self.id(t, idx));
            e[16..18].copy_from_slice(&(c as u16).to_be_bytes());
            let r = self.recs[idx].unwrap();
            if r.b7 & 0xf0 != 0 {
                let raw = t.rec(idx).raw;
                let v = rand(rng, (raw[7] >> 4) as u32) as usize;
                for k in 0..3 {
                    let o = 8 + 9 * v + 3 * k;
                    let argb = 0xff00_0000 | (raw[o] as u32) << 16 | (raw[o + 1] as u32) << 8 | raw[o + 2] as u32;
                    e[20 + 4 * k..24 + 4 * k].copy_from_slice(&argb.to_be_bytes());
                }
            }
            match c {
                2 => m[0x120..0x140].copy_from_slice(&e),
                1 => m[0x140..0x160].copy_from_slice(&e),
                _ => wear(m, &e)?,
            }
            done |= c;
        }
        Ok(done)
    }

    /// 0x81981448: a hair colour for a skin colour, from the list its place in the full skin table picks (a fresh
    /// draw, so colours can repeat within a batch).
    fn hair_for(&self, skin: u32, rng: &mut dyn FnMut() -> u32) -> u32 {
        let tb = &self.tables;
        let target = tb.skin_all.iter().take(18).position(|&s| s == skin).and_then(|p| tb.jump.get(p).copied());
        let list = target
            .and_then(|j| tb.hair.iter().find(|h| h.0 == j))
            .map(|h| &h.1)
            .unwrap_or(&tb.hair_default);
        list[rand(rng, list.len() as u32) as usize]
    }
}

/// The worn list's length: entries before the first null id (0x8196c650).
fn worn_count(m: &[u8]) -> usize {
    (0..13).take_while(|&j| m[0x160 + 32 * j..0x170 + 32 * j].iter().any(|&b| b != 0)).count()
}

/// 0x8196d1b0: an item put on - its basic outfit slot, out with what it overlaps, onto the list, then the basic
/// outfit's missing pieces back on (0x8196d0b8 with its flag 0).
fn wear(m: &mut [u8], e: &[u8; 32]) -> Result<(), String> {
    let mask = u16::from_be_bytes([e[16], e[17]]);
    if let Some(k) = BASIC.iter().position(|&b| b == mask) {
        m[0x300 + 32 * k..0x320 + 32 * k].copy_from_slice(e);
    }
    // 0x8196d050: from the end, every entry sharing a component goes (0x8196cce8 shifts the rest down).
    let mut n = worn_count(m);
    for j in (0..n).rev() {
        let o = 0x160 + 32 * j;
        if u16::from_be_bytes([m[o + 16], m[o + 17]]) & mask != 0 {
            m.copy_within(o + 32..0x160 + 32 * 13, o);
            m[0x160 + 32 * 12..0x160 + 32 * 13].fill(0);
            n -= 1;
        }
    }
    if n >= 13 {
        return Err("the worn list is full (E_FAIL)".into());
    }
    m[0x160 + 32 * n..0x180 + 32 * n].copy_from_slice(e);
    // 0x8196d0b8: only for the two stock bodies; its result is ignored.
    if BODY_IDS.iter().any(|b| m[0x120..0x130] == b[..]) {
        let cov = (0..worn_count(m)).fold(0u16, |a, j| a | u16::from_be_bytes([m[0x170 + 32 * j], m[0x171 + 32 * j]]));
        for (k, &b) in BASIC.iter().enumerate() {
            if cov & b == 0 {
                let n = worn_count(m);
                if n < 13 {
                    let src = 0x300 + 32 * k;
                    m.copy_within(src..src + 32, 0x160 + 32 * n);
                }
            }
        }
    }
    Ok(())
}
