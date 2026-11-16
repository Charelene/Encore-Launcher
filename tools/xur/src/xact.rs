//! XACT banks as the 360 stores them (big-endian, tool/format version 43): a sound bank ("SDBK", read as "KBDS") whose simple cues
//! name sounds that point at waves, and the wave bank ("WBND", read as "DNBW") that holds them. Each cue's wave is written as its own
//! RIFF file with an XMA1 format header (the same 32-byte header the dashboard's loose .xma files carry), named after the cue.
//!
//! Layouts as XACT3 defines them: the wave bank's five regions (bank data, entry metadata, seek tables, entry names, wave data), its
//! 24-byte entries (flags+duration, a packed format: tag 2 bits, channels 3, rate 18, block align 8, bits 1; play region; loop region);
//! the sound bank's header (cue counts, wave bank count, sound count, cue-name table length, then region offsets), simple cues (flags,
//! sound offset) and simple sounds (flags, category, volume, pitch, priority, entry length, then track index and wave bank index).

use std::path::Path;

fn be16(d: &[u8], o: usize) -> Result<u16, String> {
    d.get(o..o + 2)
        .map(|b| u16::from_be_bytes([b[0], b[1]]))
        .ok_or_else(|| format!("read past the end at {o:#x}"))
}
fn be32(d: &[u8], o: usize) -> Result<u32, String> {
    d.get(o..o + 4)
        .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| format!("read past the end at {o:#x}"))
}

/// A cue: its wave, the sound's pitch in cents, the playing event (1 plain, 4 with variation; 0 a simple sound) and, for 4, the event's
/// variation bytes as stored.
#[derive(Debug, Clone)]
pub struct Cue {
    pub name: String,
    pub wave: usize,
    pub pitch: i16,
    pub event: u32,
    pub extra: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct Wave {
    pub tag: u32,
    pub channels: u32,
    pub rate: u32,
    pub data: Vec<u8>,
}

/// The waves of a wave bank starting at `d[0]`.
pub fn wave_bank(d: &[u8]) -> Result<Vec<Wave>, String> {
    if d.get(..4) != Some(b"DNBW") {
        return Err("not a big-endian wave bank".into());
    }
    let region = |i: usize| -> Result<(usize, usize), String> { Ok((be32(d, 12 + i * 8)? as usize, be32(d, 16 + i * 8)? as usize)) };
    let (bank, _) = region(0)?;
    let (meta, _) = region(1)?;
    let (data, _) = region(4)?;
    let count = be32(d, bank + 4)? as usize;
    let elem = be32(d, bank + 8 + 64)? as usize;
    let mut out = Vec::new();
    for i in 0..count {
        let e = meta + i * elem;
        let fmt = be32(d, e + 4)?;
        let (off, len) = (be32(d, e + 8)? as usize, be32(d, e + 12)? as usize);
        out.push(Wave {
            tag: fmt & 3,
            channels: (fmt >> 2) & 7,
            rate: (fmt >> 5) & 0x3FFFF,
            data: d.get(data + off..data + off + len).ok_or(format!("wave {i} past the end"))?.to_vec(),
        });
    }
    Ok(out)
}

/// Every simple cue of the sound bank starting at `d[0]`.
pub fn sound_bank(d: &[u8]) -> Result<Vec<Cue>, String> {
    if d.get(..4) != Some(b"KBDS") {
        return Err("not a big-endian sound bank".into());
    }
    let simple = be16(d, 19)? as usize;
    let cues_off = be32(d, 34)? as usize;
    let names_off = be32(d, 42)? as usize;
    let mut names = Vec::new();
    let mut p = names_off;
    for _ in 0..simple {
        let end = d[p..].iter().position(|&c| c == 0).ok_or("unterminated cue name")? + p;
        names.push(String::from_utf8_lossy(&d[p..end]).into_owned());
        p = end + 1;
    }
    let mut out = Vec::new();
    for (i, name) in names.into_iter().enumerate() {
        let c = cues_off + i * 5;
        let sound = be32(d, c + 1)? as usize;
        let flags = d[sound];
        let pitch = be16(d, sound + 4)? as i16;
        if flags & 1 == 0 {
            out.push(Cue {
                name,
                wave: be16(d, sound + 9)? as usize,
                pitch,
                event: 0,
                extra: vec![],
            });
            continue;
        }
        // a complex sound: its first clip (volume u8, offset u32, filter u16), whose first event plays a wave
        let clip = be32(d, sound + 11)? as usize;
        let event = be32(d, clip + 1)? & 0x1F;
        if event != 1 && event != 4 {
            println!("{name}: first event is type {event}, not a wave");
            continue;
        }
        let wave = be16(d, clip + 9)? as usize;
        let extra = if event == 4 {
            d.get(clip + 12..clip + 24).unwrap_or(&[]).to_vec()
        } else {
            vec![]
        };
        out.push(Cue {
            name,
            wave,
            pitch,
            event,
            extra,
        });
    }
    Ok(out)
}

/// The 32-byte XMA1 header of the dashboard's loose files, with this wave's channels and rate.
pub fn riff_xma1(w: &Wave) -> Vec<u8> {
    let mut fmt = Vec::new();
    fmt.extend_from_slice(&0x0165u16.to_le_bytes()); // FormatTag: XMA1
    fmt.extend_from_slice(&16u16.to_le_bytes()); // BitsPerSample
    fmt.extend_from_slice(&0u16.to_le_bytes()); // EncodeOptions
    fmt.extend_from_slice(&0u16.to_le_bytes()); // LargestSkip
    fmt.extend_from_slice(&1u16.to_le_bytes()); // NumStreams
    fmt.push(0); // LoopCount
    fmt.push(2); // Version
    fmt.extend_from_slice(&(w.rate * w.channels * 2 / 8).to_le_bytes()); // PsuedoBytesPerSec
    fmt.extend_from_slice(&w.rate.to_le_bytes());
    fmt.extend_from_slice(&0u32.to_le_bytes()); // LoopStart
    fmt.extend_from_slice(&0u32.to_le_bytes()); // LoopEnd
    fmt.push(0); // SubframeData
    fmt.push(w.channels as u8);
    fmt.extend_from_slice(&(if w.channels == 2 { 3u16 } else { 1u16 }).to_le_bytes()); // ChannelMask
    let mut r = Vec::new();
    r.extend_from_slice(b"RIFF");
    r.extend_from_slice(&((4 + 8 + fmt.len() + 8 + w.data.len()) as u32).to_le_bytes());
    r.extend_from_slice(b"WAVEfmt ");
    r.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
    r.extend_from_slice(&fmt);
    r.extend_from_slice(b"data");
    r.extend_from_slice(&(w.data.len() as u32).to_le_bytes());
    r.extend_from_slice(&w.data);
    r
}

/// `xurdump xact <file> <out-dir>`: finds the sound bank and the wave bank in a file and writes `<cue>.xma` for every simple cue.
pub fn extract(file: &Path, out: &Path) -> Result<(), String> {
    let d = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let find = |m: &[u8]| d.windows(4).position(|w| w == m);
    let sb = find(b"KBDS").ok_or("no sound bank")?;
    let wb = find(b"DNBW").ok_or("no wave bank")?;
    let cues = sound_bank(&d[sb..])?;
    let waves = wave_bank(&d[wb..])?;
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let mut index = Vec::new();
    for c in cues {
        let (name, wi) = (c.name.clone(), c.wave);
        let w = waves.get(wi).ok_or(format!("{name}: wave {wi} is not in the bank"))?;
        index.push(format!(
            "{}	{}	{}	{}	{}",
            c.name,
            c.wave,
            c.pitch,
            c.event,
            c.extra.iter().map(|b| format!("{b:02x}")).collect::<String>()
        ));
        if w.tag != 1 {
            println!("{name}: wave {wi} is format {} (not XMA), skipped", w.tag);
            continue;
        }
        std::fs::write(out.join(format!("{name}.xma")), riff_xma1(w)).map_err(|e| e.to_string())?;
        println!("{name}: wave {wi}, {} Hz, {} ch, {} bytes", w.rate, w.channels, w.data.len());
    }
    std::fs::write(
        out.join("cues.tsv"),
        format!(
            "cue	wave	pitch_cents	event	variation
{}
",
            index.join(
                "
"
            )
        ),
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}
