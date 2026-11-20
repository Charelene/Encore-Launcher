//! Avatar animations (STRB block type 1), as the avatar library in AvatarEditor.xex reads them
//! (0x92146790 header and sections, 0x921458d8 / 0x921456b8 track sets, 0x92144208 channel quantizers).
//!
//!   header 0x28 bytes, ten little-endian u32:
//!     [0..5]  (stored at +0x5964..+0x5978 of the animation object)
//!     [6] end of section 1   [7] end of section 3   [8] end of section 2   [9] total size
//!   section 1 = [0, end1) and section 2 = [end1, end2): track sets
//!     32-bit bone count, then per bone three channel quantizers of 0x92 bits each (scale f32, offset xyz f32,
//!     widths xyz 6 bits: the HCP lattice of the mesh positions); frame data follows
//!   section 3 = [end2, end3), section 4 = [end3, total): read by 0x921453d0 and 0x92144fd8

use crate::mesh::Bits;

#[derive(Debug, Clone)]
pub struct Quant {
    pub scale: f32,
    pub off: [f32; 3],
    pub w: [usize; 3],
}

impl Quant {
    pub fn bits(&self) -> usize {
        self.w.iter().sum()
    }
    pub fn decode(&self, b: &Bits, at: usize) -> [f32; 3] {
        let (sx, sy, sz) = (self.scale * 2.0, self.scale * 2.0 * (6f32).sqrt() / 3.0, self.scale * (3f32).sqrt());
        let qx = b.get(at, self.w[0]) as u32;
        let qy = b.get(at + self.w[0], self.w[1]) as u32;
        let qz = b.get(at + self.w[0] + self.w[1], self.w[2]) as u32;
        let y = sy * qy as f32 + self.off[1];
        let mut z = qz as f32 * sz + self.off[2];
        if qy & 1 != 0 {
            z += sz / 3.0;
        }
        let mut x = qx as f32 * sx + self.off[0];
        if (qz ^ qy) & 1 != 0 {
            x += sx * 0.5;
        }
        [x, y, z]
    }
}

pub struct TrackSet {
    /// The 32-bit value in front of the bone count (stored at +0 of the track set).
    pub first: u32,
    pub bones: usize,
    /// Per bone, three channel quantizers.
    pub q: Vec<[Quant; 3]>,
    pub frame_bits: usize,
    /// Bit offset in the section where frame data starts.
    pub data_bit: usize,
}

fn quant(b: &Bits, at: usize) -> Quant {
    let f = |o: usize| f32::from_bits(b.get(at + o, 32) as u32);
    Quant {
        scale: f(0),
        off: [f(0x20), f(0x40), f(0x60)],
        w: [b.get(at + 0x80, 6) as usize, b.get(at + 0x86, 6) as usize, b.get(at + 0x8c, 6) as usize],
    }
}

pub fn track_set(d: &[u8]) -> TrackSet {
    let b = Bits::new(d);
    let first = b.get(0, 32) as u32;
    let bones = (b.get(0x20, 32) as usize).min(72);
    let mut q = Vec::with_capacity(bones);
    let mut at = 0x40;
    for _ in 0..bones {
        q.push([quant(&b, at), quant(&b, at + 0x92), quant(&b, at + 0x124)]);
        at += 0x1b6;
    }
    // 0x921456b8 walks the headers from the last bone down to bone 0: the first header is bone count-1.
    q.reverse();
    let frame_bits = q.iter().map(|c| c.iter().map(Quant::bits).sum::<usize>()).sum();
    // The set always reserves 72 bone headers (0x921456b8 reads a 0xF6E-byte block: 0x40 + 72 * 0x1B6 bits),
    // so frame data starts after all 72 whatever the bone count.
    let _ = at;
    TrackSet {
        first,
        bones,
        q,
        frame_bits,
        data_bit: 0x40 + 72 * 0x1b6,
    }
}

impl TrackSet {
    /// One frame of one bone: (translation, rotation, scale) channels, each a decoded vec3. Frame data is
    /// bone after bone, each bone its three channels in order (reading: the sampler is VMX128 code).
    pub fn sample(&self, section: &[u8], frame: usize, bone: usize) -> [[f32; 3]; 3] {
        let b = Bits::new(section);
        let mut at = self.data_bit + frame * self.frame_bits;
        for q in self.q.iter().take(bone) {
            at += q.iter().map(Quant::bits).sum::<usize>();
        }
        let q = &self.q[bone];
        let c0 = q[0].decode(&b, at);
        let c1 = q[1].decode(&b, at + q[0].bits());
        let c2 = q[2].decode(&b, at + q[0].bits() + q[1].bits());
        [c0, c1, c2]
    }

    /// Every bone of one frame, in one pass over the frame's bits.
    pub fn frame(&self, section: &[u8], frame: usize) -> Vec<[[f32; 3]; 3]> {
        let b = Bits::new(section);
        let mut at = self.data_bit + frame * self.frame_bits;
        let mut out = Vec::with_capacity(self.q.len());
        for q in &self.q {
            let mut ch = [[0f32; 3]; 3];
            for (k, c) in q.iter().enumerate() {
                ch[k] = c.decode(&b, at);
                at += c.bits();
            }
            out.push(ch);
        }
        out
    }
}

pub struct Anim {
    pub header: [u32; 10],
    pub sets: Vec<TrackSet>,
}

/// The face track at the start of section 4 = [header[7], header[9]) (the library's group 4: 0x92144fd8 ->
/// 0x92144140 reads the header, 0x921454b0 -> 0x92145268 -> 0x92145098 a frame). Header, 0x30 bytes: u32 frame
/// count, u32 channel count n, then per stream entry j a u32 bias and a u32 width, entry j being channel n-1-j.
/// Frame f starts at bit 0x180 + f x the summed widths; channel k reads its width in bits plus its bias. The five
/// channels are texture slices: 0 mouth, 1 eyebrow side 0, 2 eyebrow side 1, 3 eye side 0, 4 eye side 1.
pub struct Face {
    pub frames: usize,
    /// (width in bits, bias) per channel, in channel order.
    pub ch: Vec<(usize, u32)>,
    pub frame_bits: usize,
}

pub fn face(s4: &[u8]) -> Face {
    let b = Bits::new(s4);
    let frames = b.get(0, 32) as usize;
    let n = (b.get(0x20, 32) as usize).min(5);
    let mut ch = vec![(0usize, 0u32); n];
    for j in 0..n {
        let at = 0x40 + 0x40 * j;
        ch[n - 1 - j] = (b.get(at + 0x20, 32) as usize, b.get(at, 32) as u32);
    }
    let frame_bits = ch.iter().map(|c| c.0).sum();
    Face { frames, ch, frame_bits }
}

impl Face {
    /// The five channels at a frame; channels past the clip's count are 0 (0x921489a8), None past the last frame.
    pub fn at(&self, s4: &[u8], frame: usize) -> Option<[u32; 5]> {
        if frame >= self.frames {
            return None;
        }
        let b = Bits::new(s4);
        let mut at = 0x180 + frame * self.frame_bits;
        let mut v = [0u32; 5];
        for (k, &(w, bias)) in self.ch.iter().enumerate() {
            v[k] = (b.get(at, w) as u32).wrapping_add(bias);
            at += w;
        }
        Some(v)
    }
}

/// Section 4 of an animation block (its face track first).
pub fn section4<'a>(d: &'a [u8], header: &[u32; 10]) -> Option<&'a [u8]> {
    d.get(0x28 + header[7] as usize..0x28 + header[9] as usize)
}

pub fn parse(d: &[u8]) -> Result<Anim, String> {
    if d.len() < 0x28 {
        return Err("animation block shorter than its header".into());
    }
    let mut header = [0u32; 10];
    for (i, h) in header.iter_mut().enumerate() {
        *h = u32::from_le_bytes([d[4 * i], d[4 * i + 1], d[4 * i + 2], d[4 * i + 3]]);
    }
    let body = &d[0x28..];
    let (e1, e2) = (header[6] as usize, header[8] as usize);
    let s1 = body.get(0..e1).ok_or("section 1 past the end")?;
    let s2 = body.get(e1..e2).ok_or("section 2 past the end")?;
    Ok(Anim {
        header,
        sets: vec![track_set(s1), track_set(s2)],
    })
}
