//! Changes to a 1000-byte avatar manifest, in the layout the editor's accessors use:
//!   +0x04 width, +0x08 height (big-endian f32, -1 .. 1)
//!   0x0C, 0x1C, 0x2C  chin, nose, ears (16-byte ids)
//!   0x3C + 32 * slot  face textures (16-byte id, 16 zero bytes): 0 mouth, 1 eyes, 2 eyebrows, 3 facial hair,
//!                     4 eye shadow, 5 facial features
//!   0xFC              nine ARGB tones
//!   0x120 body, 0x140 head, 0x160 + 32 * k  13 worn entries (id, u16 low component mask, 14 zero bytes)
//!   0x300             a basic outfit: shoes, bottoms, top, hair, each an item of exactly that one component.
//!                     All 12 presets hold the worn item there when it is such an item, and keep a plain one
//!                     where a long-sleeved top (0x208) or a dress (0x800018) is worn (reading).
//! A face entry's bytes after its id are kept when the id changes (preset 00's eyebrows carry 1.0f there).

use encore_avatar::{avatar, toc};

pub const WORN: usize = 0x160;
pub const WORN_N: usize = 13;
pub const BACK: usize = 0x300;
pub const BACK_N: usize = 7;

pub fn female(m: &[u8]) -> bool {
    u16::from_be_bytes([m[0x124], m[0x125]]) == 1
}

/// 1 male, 2 female (the record tag's body bits).
pub fn body(m: &[u8]) -> u8 {
    if female(m) {
        2
    } else {
        1
    }
}

fn index_of(t: &toc::Toc, id: &[u8]) -> Option<usize> {
    avatar::stock(t, id).map(|a| a.index)
}

/// A worn entry for a record: its id, then the low 16 bits of its component mask.
pub fn entry(t: &toc::Toc, index: usize) -> [u8; 32] {
    let mut e = [0u8; 32];
    e[..16].copy_from_slice(&avatar::id_of(t, index));
    e[16..18].copy_from_slice(&((t.rec(index).flags() & 0xffff) as u16).to_be_bytes());
    e
}

pub fn worn(m: &[u8]) -> Vec<[u8; 32]> {
    (0..WORN_N)
        .filter_map(|k| {
            let o = WORN + 32 * k;
            let e: [u8; 32] = m[o..o + 32].try_into().ok()?;
            (e[..16].iter().any(|&b| b != 0)).then_some(e)
        })
        .collect()
}

/// The components of the basic outfit at 0x300, in its order.
const BASIC: [u32; 4] = [0x20, 0x10, 0x08, 0x04];

pub fn set_worn(m: &mut [u8], t: &toc::Toc, list: &[[u8; 32]]) {
    m[WORN..WORN + 32 * WORN_N].fill(0);
    for (k, e) in list.iter().take(WORN_N).enumerate() {
        m[WORN + 32 * k..WORN + 32 * k + 32].copy_from_slice(e);
    }
    let flags = |e: &[u8]| index_of(t, &e[..16]).map(|i| t.rec(i).flags());
    let old: Vec<[u8; 32]> = (0..BACK_N).filter_map(|k| m[BACK + 32 * k..BACK + 32 * k + 32].try_into().ok()).collect();
    let mut basic = Vec::new();
    for comp in BASIC {
        let worn = list.iter().find(|e| flags(&e[..]) == Some(comp));
        if let Some(e) = worn.or_else(|| old.iter().find(|e| flags(&e[..]) == Some(comp))) {
            basic.push(*e);
        }
    }
    m[BACK..BACK + 32 * BACK_N].fill(0);
    for (k, e) in basic.iter().enumerate() {
        m[BACK + 32 * k..BACK + 32 * k + 32].copy_from_slice(e);
    }
}

/// Record indices of the worn items.
pub fn worn_records(m: &[u8], t: &toc::Toc) -> Vec<usize> {
    worn(m).iter().filter_map(|e| index_of(t, &e[..16])).collect()
}

/// Component bits an item occupies (the mask without the outfit flag 0x800000).
fn occupies(flags: u32) -> u32 {
    flags & 0x7f_ffff
}

/// Puts an item on, taking off whatever shares a component with it.
pub fn wear(m: &mut [u8], t: &toc::Toc, index: usize) {
    let mine = occupies(t.rec(index).flags());
    let mut list: Vec<[u8; 32]> = worn(m)
        .into_iter()
        .filter(|e| match index_of(t, &e[..16]) {
            Some(i) => occupies(t.rec(i).flags()) & mine == 0,
            None => true,
        })
        .collect();
    list.push(entry(t, index));
    set_worn(m, t, &list);
}

/// Takes off every worn item whose component mask passes `pred`.
pub fn take_off(m: &mut [u8], t: &toc::Toc, pred: fn(u32) -> bool) {
    let list: Vec<[u8; 32]> = worn(m)
        .into_iter()
        .filter(|e| index_of(t, &e[..16]).map(|i| !pred(t.rec(i).flags())).unwrap_or(true))
        .collect();
    set_worn(m, t, &list);
}

/// 0x9213c668 with a component mask: every worn entry whose u16 mask (entry +0x10) shares a bit with it goes
/// (0x9213c420, the list closing up behind it), then each basic outfit piece at 0x300 (shoes, bottoms, top, hair)
/// whose component nothing worn covers any more is put back on the end (0x9213c488 with its flag 0). The start
/// screen strips 0x1fc0 - headwear, gloves, glasses, wristwear, earrings, rings, props - from its lineup.
pub fn strip(m: &mut [u8], mask: u16) {
    let mask_of = |m: &[u8], k: usize| u16::from_be_bytes([m[WORN + 32 * k + 16], m[WORN + 32 * k + 17]]);
    let count = |m: &[u8]| {
        (0..WORN_N)
            .take_while(|&k| m[WORN + 32 * k..WORN + 32 * k + 16].iter().any(|&b| b != 0))
            .count()
    };
    let mut n = count(m);
    let mut k = 0;
    while k < n {
        if mask_of(m, k) & mask != 0 {
            m.copy_within(WORN + 32 * (k + 1)..WORN + 32 * WORN_N, WORN + 32 * k);
            m[WORN + 32 * (WORN_N - 1)..WORN + 32 * WORN_N].fill(0);
            n -= 1;
        } else {
            k += 1;
        }
    }
    let cov = (0..n).fold(0u16, |a, k| a | mask_of(m, k));
    for (k, &c) in BASIC.iter().enumerate() {
        let src = BACK + 32 * k;
        if cov & c as u16 == 0 && m[src..src + 16].iter().any(|&b| b != 0) {
            let n = count(m);
            if n < WORN_N {
                m.copy_within(src..src + 32, WORN + 32 * n);
            }
        }
    }
}

/// Component bits covered by what is worn.
pub fn covered(m: &[u8], t: &toc::Toc) -> u32 {
    worn_records(m, t).iter().fold(0, |a, &i| a | occupies(t.rec(i).flags()))
}

pub fn shape(m: &[u8], t: &toc::Toc, k: usize) -> Option<usize> {
    index_of(t, &m[0x0c + 16 * k..0x1c + 16 * k])
}

pub fn set_shape(m: &mut [u8], t: &toc::Toc, k: usize, index: usize) {
    m[0x0c + 16 * k..0x1c + 16 * k].copy_from_slice(&avatar::id_of(t, index));
}

pub fn face(m: &[u8], t: &toc::Toc, slot: usize) -> Option<usize> {
    let o = 0x3c + 32 * slot;
    index_of(t, &m[o..o + 16])
}

pub fn set_face(m: &mut [u8], t: &toc::Toc, slot: usize, index: Option<usize>) {
    let o = 0x3c + 32 * slot;
    match index {
        Some(i) => m[o..o + 16].copy_from_slice(&avatar::id_of(t, i)),
        None => m[o..o + 32].fill(0),
    }
}

pub fn tone(m: &[u8], k: usize) -> u32 {
    let o = 0xfc + 4 * k;
    u32::from_be_bytes([m[o], m[o + 1], m[o + 2], m[o + 3]])
}

pub fn set_tone(m: &mut [u8], k: usize, argb: u32) {
    m[0xfc + 4 * k..0x100 + 4 * k].copy_from_slice(&argb.to_be_bytes());
}

/// (width, height).
pub fn size(m: &[u8]) -> (f32, f32) {
    let f = |o: usize| f32::from_bits(u32::from_be_bytes([m[o], m[o + 1], m[o + 2], m[o + 3]]));
    (f(4), f(8))
}

pub fn set_size(m: &mut [u8], width: f32, height: f32) {
    m[4..8].copy_from_slice(&width.to_bits().to_be_bytes());
    m[8..12].copy_from_slice(&height.to_bits().to_be_bytes());
}
