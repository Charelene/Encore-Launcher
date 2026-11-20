//! The package's zips: every entry stored, its CRC and sizes in the local header and no data descriptor, no times,
//! names sorted bytewise; byte for byte what avd's writeZip (Go's archive/zip CreateRaw) writes. The game reads a
//! driver zip only so (a streamed zip with flag 8 and zero sizes read as missing files, win1 2026-11-19).

use std::collections::BTreeMap;

pub fn zip_bytes(files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, String> {
    let total: usize = files.iter().map(|(n, d)| 30 + n.len() + d.len() + 46 + n.len()).sum::<usize>() + 22;
    if total > u32::MAX as usize || files.len() > u16::MAX as usize {
        return Err("zip too large for a 32-bit zip".into());
    }
    let mut out = Vec::with_capacity(total);
    let mut dir = Vec::new();
    for (name, data) in files {
        let crc = crc32fast::hash(data);
        let off = out.len() as u32;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&[0u8; 10]); // version, flags, method, time, date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        dir.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        dir.extend_from_slice(&[0u8; 12]); // creator, reader, flags, method, time, date
        dir.extend_from_slice(&crc.to_le_bytes());
        dir.extend_from_slice(&(data.len() as u32).to_le_bytes());
        dir.extend_from_slice(&(data.len() as u32).to_le_bytes());
        dir.extend_from_slice(&(name.len() as u16).to_le_bytes());
        dir.extend_from_slice(&[0u8; 12]); // extra, comment, disk, internal attributes, external attributes
        dir.extend_from_slice(&off.to_le_bytes());
        dir.extend_from_slice(name.as_bytes());
    }
    let start = out.len() as u32;
    let size = dir.len() as u32;
    out.extend_from_slice(&dir);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0u8; 4]);
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&start.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    Ok(out)
}

/// avd's checkZip: every local header carries its CRC and sizes, no entry uses a data descriptor or compression.
pub fn check(raw: &[u8]) -> Result<(), String> {
    let u16a = |o: usize| u16::from_le_bytes([raw[o], raw[o + 1]]);
    let u32a = |o: usize| u32::from_le_bytes([raw[o], raw[o + 1], raw[o + 2], raw[o + 3]]);
    if raw.len() < 22 || u32a(raw.len() - 22) != 0x0605_4b50 {
        return Err("no end of central directory".into());
    }
    let e = raw.len() - 22;
    let (n, mut c) = (u16a(e + 10) as usize, u32a(e + 16) as usize);
    for _ in 0..n {
        if c + 46 > raw.len() || u32a(c) != 0x0201_4b50 {
            return Err("bad central directory".into());
        }
        let (crc, csize, usize_, nl, xl, cl, off) = (
            u32a(c + 16),
            u32a(c + 20),
            u32a(c + 24),
            u16a(c + 28) as usize,
            u16a(c + 30) as usize,
            u16a(c + 32) as usize,
            u32a(c + 42) as usize,
        );
        let name = String::from_utf8_lossy(&raw[c + 46..c + 46 + nl]).into_owned();
        if off + 30 > raw.len() || u32a(off) != 0x0403_4b50 {
            return Err(format!("{name}: no local header"));
        }
        let (flags, method, lcrc, lc, lu) = (u16a(off + 6), u16a(off + 8), u32a(off + 14), u32a(off + 18), u32a(off + 22));
        if flags & 8 != 0 || method != 0 || lc != usize_ || lu != usize_ || csize != usize_ || lcrc != crc {
            return Err(format!("{name}: local header flags {flags:#x} method {method} sizes {lc}/{lu}"));
        }
        c += 46 + nl + xl + cl;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zips_read_back_and_carry_their_sizes_in_the_local_headers() {
        let mut f = BTreeMap::new();
        f.insert("driver.gr2".to_string(), vec![1u8; 100]);
        f.insert("Textures/a.swatchbin".to_string(), vec![2u8; 10]);
        let z = zip_bytes(&f).unwrap();
        check(&z).unwrap();
        let mut r = zip::ZipArchive::new(std::io::Cursor::new(z.clone())).unwrap();
        assert_eq!(r.len(), 2);
        // names sorted bytewise, as Go's sort.Strings: upper case first
        assert_eq!(r.by_index(0).unwrap().name().unwrap(), "Textures/a.swatchbin");
        let mut d = Vec::new();
        std::io::Read::read_to_end(&mut r.by_index(1).unwrap(), &mut d).unwrap();
        assert_eq!(d, vec![1u8; 100]);
        // the first local header: version, flags, method, time and date all zero, then the CRC and both sizes
        assert_eq!(&z[4..14], &[0u8; 10]);
        assert_eq!(u32::from_le_bytes(z[18..22].try_into().unwrap()), 10);
    }
}
