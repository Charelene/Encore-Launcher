//! The 1000-byte avatar manifest (XAVATAR_METADATA) a profile keeps, as the 12 presets of
//! Guide.AvatarMiniCreator and the editor's own Wavatar.AvatarMetadata store it.
//!
//! Read from those files (2.0.17559); meanings still inferred are marked "(?)":
//!   0x000  4   (?) version / flags
//!   0x004  4   f32 (?) height
//!   0x008  4   f32 (?) weight
//!   0x00C  15 x 16  face part ids in fixed slots
//!   0x0FC  9 x 4    ARGB colours
//!   0x120  N x 32   asset entries: id (16), then 16 bytes (u16 component mask, colours (?))
//! A stock asset id is {component mask:u32}-{AvatarAssetPack.toc record index:u16}-{body type:u16}-C1C8F109A19CB2E0.

use crate::toc::{guid, Toc};

pub const SIZE: usize = 1000;
pub const STOCK_TAIL: [u8; 8] = [0xc1, 0xc8, 0xf1, 0x09, 0xa1, 0x9c, 0xb2, 0xe0];

fn be32(d: &[u8], o: usize) -> u32 {
    u32::from_be_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}

/// What a 16-byte id names: the pack record for a stock id, else just the id.
pub fn describe(id: &[u8], toc: Option<&Toc>) -> String {
    if id.iter().all(|&b| b == 0) {
        return "-".into();
    }
    let g = guid(id);
    let mask = be32(id, 0);
    let idx = u16::from_be_bytes([id[4], id[5]]) as usize;
    let body = u16::from_be_bytes([id[6], id[7]]);
    if id[8..16] != STOCK_TAIL {
        return format!("{g} (not a stock id)");
    }
    match toc {
        Some(t) if idx < t.count => {
            let r = t.rec(idx);
            let ok = if r.flags() == mask { "" } else { " MASK MISMATCH" };
            format!(
                "{g}  #{idx} \"{}\" / \"{}\" mask {mask:08x} body {body}{ok}",
                t.string(r.name_off(1)),
                t.string(r.name_off(0))
            )
        }
        _ => format!("{g}  #{idx} mask {mask:08x} body {body}"),
    }
}

pub fn print(m: &[u8], toc: Option<&Toc>) -> Result<(), String> {
    if m.len() != SIZE {
        return Err(format!("a manifest is {SIZE} bytes, this is {}", m.len()));
    }
    println!(
        "head  {:08x}  f32 {}  f32 {}",
        be32(m, 0),
        f32::from_bits(be32(m, 4)),
        f32::from_bits(be32(m, 8))
    );
    for s in 0..15 {
        let o = 0x0c + 16 * s;
        println!("face[{s:2}] @{o:03x}  {}", describe(&m[o..o + 16], toc));
    }
    let cols: Vec<String> = (0..9).map(|i| format!("{:08x}", be32(m, 0xfc + 4 * i))).collect();
    println!("colours @0fc  {}", cols.join(" "));
    let mut o = 0x120;
    let mut i = 0;
    while o + 32 <= SIZE {
        let e = &m[o..o + 32];
        if e.iter().any(|&b| b != 0) {
            let rest: Vec<String> = e[16..]
                .chunks(4)
                .map(|c| format!("{:02x}{:02x}{:02x}{:02x}", c[0], c[1], c[2], c[3]))
                .collect();
            println!("asset[{i:2}] @{o:03x}  {}  | {}", describe(&e[..16], toc), rest.join(" "));
        }
        o += 32;
        i += 1;
    }
    if o < SIZE {
        let tail = &m[o..];
        if tail.iter().any(|&b| b != 0) {
            println!("tail @{o:03x}: {}", tail.iter().map(|b| format!("{b:02x}")).collect::<String>());
        }
    }
    Ok(())
}
