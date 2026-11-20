//! Xbox 360 (Xenos) shaders: the D3D shader container the XDK embeds, its constant table, and a microcode
//! disassembler good enough to read the avatar library's shaders.
//!
//! Instruction layouts and opcode names follow Xenia (xenia-project/xenia, BSD-3-Clause, src/xenia/gpu/ucode.h).
//! Container read from the AvatarEditor.xex image (2.0.17559):
//!   +0x00 magic 0x102A1100 (pixel) / 0x102A1101 (vertex)
//!   +0x04 offset of the program data      +0x08 size of the program data
//!   +0x10 offset of the constant table (a D3DX CTAB with a leading size word)
//!   +0x18 offset of the program info: literal bytes, microcode bytes, ...
//!   program data = literal float constants, then the microcode (big-endian dwords).

use std::collections::BTreeMap;

fn be32(d: &[u8], o: usize) -> u32 {
    u32::from_be_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}
fn be16(d: &[u8], o: usize) -> u16 {
    u16::from_be_bytes([d[o], d[o + 1]])
}
fn cstr(d: &[u8], o: usize) -> String {
    let end = d[o..].iter().position(|&b| b == 0).map(|p| o + p).unwrap_or(d.len());
    String::from_utf8_lossy(&d[o..end]).into_owned()
}

pub struct Shader {
    pub at: usize,
    pub pixel: bool,
    pub name: String,
    /// (register set, index) -> name; set 0 bool, 1 int, 2 float4, 3 sampler.
    pub consts: BTreeMap<(u16, u16), (String, u16)>,
    pub literals: Vec<[f32; 4]>,
    pub micro: Vec<u32>,
}

/// Every shader container in an image, named after the debug path that precedes it.
pub fn find(img: &[u8]) -> Vec<Shader> {
    let mut out = Vec::new();
    let mut o = 0;
    while o + 0x40 < img.len() {
        let m = be32(img, o);
        if (m == 0x102a_1100 || m == 0x102a_1101) && o % 4 == 0 {
            if let Some(s) = parse(img, o) {
                out.push(s);
            }
        }
        o += 4;
    }
    out
}

fn parse(img: &[u8], at: usize) -> Option<Shader> {
    let data_off = be32(img, at + 4) as usize;
    let data_size = be32(img, at + 8) as usize;
    let ctab_off = be32(img, at + 0x10) as usize;
    let info_off = be32(img, at + 0x18) as usize;
    if data_off == 0 || data_off > 0x10000 || data_size > 0x40000 || info_off > data_off || ctab_off > info_off {
        return None;
    }
    let end = at + data_off + data_size;
    if end > img.len() {
        return None;
    }
    // Debug path: a length-prefixed string after the 0x24-byte header.
    let plen = be32(img, at + 0x28) as usize;
    let name = if plen > 0 && plen < 0x200 {
        let p = cstr(img, at + 0x2c);
        p.rsplit('\\').next().unwrap_or(&p).trim_end_matches(".updb").to_string()
    } else {
        format!("shader@{at:x}")
    };
    // Constant table: size word, then the D3DXSHADER_CONSTANTTABLE (offsets relative to it).
    let ct = at + ctab_off + 4;
    let mut consts = BTreeMap::new();
    if img.get(ct..ct + 0x1c).is_some() && be32(img, ct) == 0x1c {
        let n = be32(img, ct + 0xc) as usize;
        let info = ct + be32(img, ct + 0x10) as usize;
        for i in 0..n.min(256) {
            let e = info + 20 * i;
            if e + 20 > img.len() {
                break;
            }
            let nm = cstr(img, ct + be32(img, e) as usize);
            consts.insert((be16(img, e + 4), be16(img, e + 6)), (nm, be16(img, e + 8)));
        }
    }
    let lit_bytes = be32(img, at + info_off) as usize;
    let mic_bytes = be32(img, at + info_off + 4) as usize;
    let d0 = at + data_off;
    if lit_bytes + mic_bytes > data_size {
        return None;
    }
    let literals = (0..lit_bytes / 16)
        .map(|i| {
            let o = d0 + 16 * i;
            [0, 1, 2, 3].map(|k| f32::from_bits(be32(img, o + 4 * k)))
        })
        .collect();
    let micro = (0..mic_bytes / 4).map(|i| be32(img, d0 + lit_bytes + 4 * i)).collect();
    Some(Shader {
        at,
        pixel: be32(img, at) == 0x102a_1100,
        name,
        consts,
        literals,
        micro,
    })
}

const VEC_OPS: [(&str, usize); 30] = [
    ("add", 2),
    ("mul", 2),
    ("max", 2),
    ("min", 2),
    ("seq", 2),
    ("sgt", 2),
    ("sge", 2),
    ("sne", 2),
    ("frc", 1),
    ("trunc", 1),
    ("floor", 1),
    ("mad", 3),
    ("cndeq", 3),
    ("cndge", 3),
    ("cndgt", 3),
    ("dp4", 2),
    ("dp3", 2),
    ("dp2add", 3),
    ("cube", 2),
    ("max4", 1),
    ("setp_eq_push", 2),
    ("setp_ne_push", 2),
    ("setp_gt_push", 2),
    ("setp_ge_push", 2),
    ("kill_eq", 2),
    ("kill_gt", 2),
    ("kill_ge", 2),
    ("kill_ne", 2),
    ("dst", 2),
    ("maxa", 2),
];
const SCA_OPS: [&str; 51] = [
    "adds",
    "adds_prev",
    "muls",
    "muls_prev",
    "muls_prev2",
    "maxs",
    "mins",
    "seqs",
    "sgts",
    "sges",
    "snes",
    "frcs",
    "truncs",
    "floors",
    "exp",
    "logc",
    "log",
    "rcpc",
    "rcpf",
    "rcp",
    "rsqc",
    "rsqf",
    "rsq",
    "maxas",
    "maxasf",
    "subs",
    "subs_prev",
    "setp_eq",
    "setp_ne",
    "setp_gt",
    "setp_ge",
    "setp_inv",
    "setp_pop",
    "setp_clr",
    "setp_rstr",
    "kills_eq",
    "kills_gt",
    "kills_ge",
    "kills_ne",
    "kills_one",
    "sqrt",
    "?41",
    "mulsc0",
    "mulsc1",
    "addsc0",
    "addsc1",
    "subsc0",
    "subsc1",
    "sin",
    "cos",
    "retain_prev",
];

fn mask(m: u32) -> String {
    "xyzw".chars().enumerate().map(|(i, c)| if m >> i & 1 != 0 { c } else { '_' }).collect()
}

fn swz(s: u32) -> String {
    let c: Vec<char> = (0..4).map(|i| "xyzw".as_bytes()[(((s >> (2 * i)) + i) & 3) as usize] as char).collect();
    let all: String = c.iter().collect();
    if all == "xyzw" {
        String::new()
    } else {
        format!(".{all}")
    }
}

impl Shader {
    fn cname(&self, idx: u32) -> String {
        // A float constant register may sit inside an array (count > 1).
        for ((set, start), (nm, cnt)) in &self.consts {
            if *set == 2 && idx >= *start as u32 && idx < (*start + *cnt) as u32 {
                return if *cnt > 1 {
                    format!("{nm}[{}]", idx - *start as u32)
                } else {
                    nm.clone()
                };
            }
        }
        String::new()
    }

    fn sampler(&self, idx: u32) -> String {
        self.consts.get(&(3, idx as u16)).map(|c| c.0.clone()).unwrap_or_default()
    }

    fn src(&self, w: [u32; 3], i: usize) -> String {
        let (reg, sel, neg, sw) = match i {
            1 => ((w[2] >> 16) & 0xff, (w[2] >> 31) & 1, (w[1] >> 26) & 1, (w[1] >> 16) & 0xff),
            2 => ((w[2] >> 8) & 0xff, (w[2] >> 30) & 1, (w[1] >> 25) & 1, (w[1] >> 8) & 0xff),
            _ => (w[2] & 0xff, (w[2] >> 29) & 1, (w[1] >> 24) & 1, w[1] & 0xff),
        };
        let abs_consts = (w[0] >> 7) & 1 != 0;
        let (base, abs) = if sel == 1 {
            (format!("r{}{}", reg & 0x3f, if reg & 0x40 != 0 { "[aL]" } else { "" }), reg & 0x80 != 0)
        } else {
            let n = self.cname(reg);
            (if n.is_empty() { format!("c{reg}") } else { format!("c{reg}<{n}>") }, abs_consts)
        };
        let mut s = format!("{base}{}", swz(sw));
        if abs {
            s = format!("|{s}|");
        }
        if neg != 0 {
            s = format!("-{s}");
        }
        s
    }

    fn alu(&self, w: [u32; 3]) -> String {
        let vdst = w[0] & 0x3f;
        let sdst = (w[0] >> 8) & 0x3f;
        let export = (w[0] >> 15) & 1 != 0;
        let vmask = (w[0] >> 16) & 0xf;
        let smask = (w[0] >> 20) & 0xf;
        let vclamp = (w[0] >> 24) & 1 != 0;
        let sclamp = (w[0] >> 25) & 1 != 0;
        let sop = (w[0] >> 26) & 0x3f;
        let vop = (w[2] >> 24) & 0x1f;
        let pred = (w[1] >> 28) & 1 != 0;
        let pcond = (w[1] >> 27) & 1 != 0;
        let dst = |r: u32| {
            if export {
                if self.pixel {
                    if r == 61 {
                        "oDepth".to_string()
                    } else {
                        format!("oC{r}")
                    }
                } else if r == 62 {
                    "oPos".into()
                } else {
                    format!("o{r}")
                }
            } else {
                format!("r{r}")
            }
        };
        let mut out = String::new();
        if pred {
            out.push_str(if pcond { "(p) " } else { "(!p) " });
        }
        if vmask != 0 || (20..=27).contains(&vop) {
            let (nm, n) = VEC_OPS.get(vop as usize).copied().unwrap_or(("?vec", 2));
            let srcs: Vec<String> = (1..=n).map(|i| self.src(w, i)).collect();
            out.push_str(&format!(
                "{nm}{} {}.{}, {}",
                if vclamp { "_sat" } else { "" },
                dst(vdst),
                mask(vmask),
                srcs.join(", ")
            ));
        }
        if smask != 0 || (27..=40).contains(&sop) {
            let nm = SCA_OPS.get(sop as usize).copied().unwrap_or("?sca");
            if !out.is_empty() && !out.ends_with(' ') {
                out.push_str("  +  ");
            }
            // Scalar operands (ucode.h): a = src3 component (3 + swz[6:7]) & 3, b = src3 component swz[0:1].
            // mulsc/addsc/subsc: a from the constant c[src3_reg], b from temp r[(op & 1) | sel3 << 1 | swz[2:5]].
            let sw3 = w[1] & 0xff;
            let reg3 = w[2] & 0xff;
            let sel3 = (w[2] >> 29) & 1;
            let neg3 = (w[1] >> 24) & 1 != 0;
            let ca = "xyzw".as_bytes()[((3 + (sw3 >> 6)) & 3) as usize] as char;
            let cb = "xyzw".as_bytes()[(sw3 & 3) as usize] as char;
            let n = if neg3 { "-" } else { "" };
            let operands = if (42..=47).contains(&sop) {
                let t = (sop & 1) | (sel3 << 1) | (sw3 & 0x3c);
                let cn = self.cname(reg3);
                format!(
                    "{n}c{reg3}{}.{ca}, {n}r{t}.{cb}",
                    if cn.is_empty() { String::new() } else { format!("<{cn}>") }
                )
            } else {
                let base = if sel3 == 1 {
                    format!("r{}", reg3 & 0x3f)
                } else {
                    let cn = self.cname(reg3);
                    format!("c{reg3}{}", if cn.is_empty() { String::new() } else { format!("<{cn}>") })
                };
                format!("{n}{base}.{ca}{cb}  (a=.{ca} b=.{cb})")
            };
            let sd = if export { dst(vdst) } else { format!("r{sdst}") };
            out.push_str(&format!("{nm}{} {}.{}, {}", if sclamp { "_sat" } else { "" }, sd, mask(smask), operands));
        }
        out
    }

    fn fetch(&self, w: [u32; 3]) -> String {
        let op = w[0] & 0x1f;
        let src = (w[0] >> 5) & 0x3f;
        let dst = (w[0] >> 12) & 0x3f;
        if op == 1 {
            let tf = (w[0] >> 20) & 0x1f;
            let ss = (w[0] >> 26) & 0x3f;
            let sw: String = (0..3).map(|i| "xyzw".as_bytes()[((ss >> (2 * i)) & 3) as usize] as char).collect();
            let ds = w[1] & 0xfff;
            let dsw: String = (0..4)
                .map(|i| match (ds >> (3 * i)) & 7 {
                    0 => 'x',
                    1 => 'y',
                    2 => 'z',
                    3 => 'w',
                    4 => '0',
                    5 => '1',
                    _ => '_',
                })
                .collect();
            format!("tfetch r{dst}.{dsw}, r{src}.{sw}, tf{tf}<{}>", self.sampler(tf))
        } else if op == 0 {
            format!("vfetch r{dst}, r{src}, (vertex fetch {:08x} {:08x} {:08x})", w[0], w[1], w[2])
        } else {
            format!("fetch op {op} r{dst}, r{src} ({:08x} {:08x} {:08x})", w[0], w[1], w[2])
        }
    }

    pub fn disasm(&self) -> String {
        let mut s = format!("// {} ({}) at 0x{:x}\n", self.name, if self.pixel { "pixel" } else { "vertex" }, self.at);
        for ((set, idx), (nm, cnt)) in &self.consts {
            let kind = ["b", "i", "c", "s"].get(*set as usize).copied().unwrap_or("?");
            s.push_str(&format!("// {kind}{idx} x{cnt}  {nm}\n"));
        }
        for (i, l) in self.literals.iter().enumerate() {
            s.push_str(&format!("// literal {i}: {:?}\n", l));
        }
        // Control flow: pairs packed in three dwords, until the first exec-end.
        let mut cfs = Vec::new();
        let mut i = 0;
        'cf: while i + 3 <= self.micro.len() {
            let (a, b, c) = (self.micro[i], self.micro[i + 1], self.micro[i + 2]);
            for (d0, d1) in [(a, b & 0xffff), ((b >> 16) | (c << 16), c >> 16)] {
                let op = d1 >> 12;
                cfs.push((d0, d1));
                if matches!(op, 2 | 4 | 6 | 14) {
                    break 'cf;
                }
            }
            i += 3;
        }
        for (d0, d1) in &cfs {
            let op = d1 >> 12;
            let names = [
                "nop",
                "exec",
                "exec_end",
                "cexec",
                "cexec_end",
                "cexec_pred",
                "cexec_pred_end",
                "loop_start",
                "loop_end",
                "ccall",
                "return",
                "cjmp",
                "alloc",
                "cexec_pred_clean",
                "cexec_pred_clean_end",
                "mark_vs_fetch_done",
            ];
            let nm = names[op as usize];
            if matches!(op, 1 | 2 | 3 | 4 | 5 | 6 | 13 | 14) {
                let addr = d0 & 0xfff;
                let count = (d0 >> 12) & 7;
                let seq = (d0 >> 16) & 0xfff;
                let extra = if matches!(op, 3 | 4) {
                    format!(" b{} == {}", (d1 >> 2) & 0xff, (d1 >> 10) & 1)
                } else if matches!(op, 5 | 6 | 13 | 14) {
                    format!(" p == {}", (d1 >> 10) & 1)
                } else {
                    String::new()
                };
                s.push_str(&format!("{nm} addr {addr} count {count}{extra}\n"));
                for k in 0..count {
                    let at = ((addr + k) * 3) as usize;
                    if at + 3 > self.micro.len() {
                        break;
                    }
                    let w = [self.micro[at], self.micro[at + 1], self.micro[at + 2]];
                    let is_fetch = (seq >> (2 * k)) & 1 != 0;
                    let line = if is_fetch { self.fetch(w) } else { self.alu(w) };
                    s.push_str(&format!("  {:3}  {line}\n", addr + k));
                }
            } else if op == 12 {
                s.push_str(&format!(
                    "alloc {} size {}\n",
                    ["none", "position/colors", "interpolators", "memory"][((d1 >> 9) & 3) as usize],
                    d0 & 7
                ));
            } else {
                s.push_str(&format!("{nm} {d0:08x} {d1:04x}\n"));
            }
        }
        s
    }
}
