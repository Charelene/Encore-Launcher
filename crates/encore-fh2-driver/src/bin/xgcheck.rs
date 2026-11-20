//! xgcheck: durango.rs held to Microsoft's xg.dll from a local GDK (loaded at run time from `XG_DLL`, as avd did;
//! never shipped, never needed by the build). Development check only.
//!
//!   xgcheck layout <fmt> <w> <h> <mips>          xg's layout of a 2D_THIN texture, per mip
//!   xgcheck map <fmt> <w> <h> <mips> <mip>       xg's byte offset of every element of one mip (as a grid)
//!   xgcheck compare [quick]                      tile and detile with durango.rs and with xg.dll, byte for byte

#[cfg(not(windows))]
fn main() {
    eprintln!("xgcheck runs on Windows only");
}

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match win::run(&args) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(windows)]
mod win {
    use encore_fh2_driver::durango;
    use encore_fh2_driver::swatch::{self, Texture};
    use std::ffi::c_void;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    const XG_DEFAULT: &str =
        r"S:\Forza\Projects\FH2MP\scratch\gdk\gdk-2020\Microsoft GXDK x86-x86_en-us\Microsoft GDK\200600\GXDK\bin\XboxOne\xg.dll";

    #[repr(C)]
    struct Desc {
        width: u32,
        height: u32,
        mips: u32,
        array: u32,
        format: i32,
        count: u32,
        quality: u32,
        usage: i32,
        bind: u32,
        cpu: u32,
        misc: u32,
        esram_off: u32,
        esram_use: u32,
        tile: i32,
        pitch: u32,
    }

    type Create = unsafe extern "system" fn(*const Desc, *mut *mut c_void) -> i32;

    pub struct Computer {
        ptr: *mut c_void,
        vt: *const usize,
    }

    #[derive(Debug, Default, Clone)]
    pub struct Mip {
        pub size: u64,
        pub offset: u64,
        pub pitch_px: u32,
        pub align: u32,
        pub pad_w: u32,
        pub pad_h: u32,
        pub w: u32,
        pub h: u32,
        pub tile: i32,
        pub bank_mask: u64,
        pub bank_slice: u64,
    }

    fn create_fn() -> Result<Create, String> {
        let path = std::env::var("XG_DLL").unwrap_or_else(|_| XG_DEFAULT.into());
        let w: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
        unsafe {
            let h = LoadLibraryW(w.as_ptr());
            if h.is_null() {
                return Err(format!("{path}: not loaded"));
            }
            let p = GetProcAddress(h, c"XGCreateTexture2DComputer".as_ptr() as *const u8).ok_or("no XGCreateTexture2DComputer")?;
            Ok(std::mem::transmute::<unsafe extern "system" fn() -> isize, Create>(p))
        }
    }

    impl Computer {
        pub fn new(fmt: u32, w: usize, h: usize, mips: usize, tile: i32) -> Result<Computer, String> {
            let f = create_fn()?;
            let d = Desc {
                width: w as u32,
                height: h as u32,
                mips: mips as u32,
                array: 1,
                format: fmt as i32,
                count: 1,
                quality: 0,
                usage: 0,
                bind: 8,
                cpu: 0,
                misc: 0,
                esram_off: 0,
                esram_use: 0,
                tile,
                pitch: 0,
            };
            let mut ptr = std::ptr::null_mut();
            let r = unsafe { f(&d, &mut ptr) };
            if r < 0 {
                return Err(format!("XGCreateTexture2DComputer {:#x}", r as u32));
            }
            let vt = unsafe { *(ptr as *const *const usize) };
            Ok(Computer { ptr, vt })
        }

        fn f(&self, i: usize) -> usize {
            unsafe { *self.vt.add(i) }
        }

        pub fn layout(&self) -> Result<(u64, Vec<Mip>), String> {
            let mut buf = vec![0u8; 8192];
            let g: unsafe extern "system" fn(*mut c_void, *mut u8) -> i32 = unsafe { std::mem::transmute(self.f(2)) };
            let r = unsafe { g(self.ptr, buf.as_mut_ptr()) };
            if r < 0 {
                return Err(format!("GetResourceLayout {:#x}", r as u32));
            }
            let u64a = |o: usize| u64::from_le_bytes(buf[o..o + 8].try_into().unwrap());
            let u32a = |o: usize| u32::from_le_bytes(buf[o..o + 4].try_into().unwrap());
            let size = u64a(0);
            let n = u32a(16) as usize;
            let plane = 24;
            let mut mips = Vec::new();
            for m in 0..n {
                let o = plane + 40 + 96 * m;
                mips.push(Mip {
                    size: u64a(o),
                    offset: u64a(o + 8),
                    pitch_px: u32a(o + 24),
                    align: u32a(o + 32),
                    pad_w: u32a(o + 36),
                    pad_h: u32a(o + 40),
                    w: u32a(o + 48),
                    h: u32a(o + 52),
                    tile: u32a(o + 64) as i32,
                    bank_mask: u64a(o + 72),
                    bank_slice: u64a(o + 80),
                });
            }
            Ok((size, mips))
        }

        pub fn offset(&self, mip: u32, x: u64, y: u32) -> u64 {
            let g: unsafe extern "system" fn(*mut c_void, u32, u32, u64, u32, u32, u32) -> u64 = unsafe { std::mem::transmute(self.f(6)) };
            unsafe { g(self.ptr, 0, mip, x, y, 0, 0) }
        }

        pub fn copy_into(&self, base: &mut [u8], mip: u32, src: &[u8], pitch: u32) -> Result<(), String> {
            let g: unsafe extern "system" fn(*mut c_void, *mut u8, u32, u32, *const u8, u32, u32) -> i32 = unsafe { std::mem::transmute(self.f(8)) };
            let r = unsafe { g(self.ptr, base.as_mut_ptr(), 0, mip, src.as_ptr(), pitch, 0) };
            if r < 0 {
                Err(format!("CopyIntoSubresource {:#x}", r as u32))
            } else {
                Ok(())
            }
        }

        pub fn copy_from(&self, dst: &mut [u8], mip: u32, base: &[u8], pitch: u32) -> Result<(), String> {
            let g: unsafe extern "system" fn(*mut c_void, *mut u8, u32, u32, *const u8, u32, u32) -> i32 = unsafe { std::mem::transmute(self.f(9)) };
            let r = unsafe { g(self.ptr, dst.as_mut_ptr(), 0, mip, base.as_ptr(), pitch, 0) };
            if r < 0 {
                Err(format!("CopyFromSubresource {:#x}", r as u32))
            } else {
                Ok(())
            }
        }
    }

    impl Drop for Computer {
        fn drop(&mut self) {
            let g: unsafe extern "system" fn(*mut c_void) -> u32 = unsafe { std::mem::transmute(self.f(1)) };
            unsafe { g(self.ptr) };
        }
    }

    fn row_pitch(f: u32, w: usize) -> usize {
        match swatch::block_bytes(f) {
            Some(bb) => w.div_ceil(4).max(1) * bb,
            None => w * 4,
        }
    }

    /// xg's tiling of a linear mip chain (the buffer zeroed first, as avd's was).
    pub fn xg_tile(t: &Texture, tile: i32) -> Result<Vec<u8>, String> {
        let c = Computer::new(t.fmt, t.w, t.h, t.mips.len(), tile)?;
        let (size, _) = c.layout()?;
        let mut buf = vec![0u8; size as usize];
        for (m, (w, _)) in swatch::mip_dims(t.w, t.h, t.mips.len()).into_iter().enumerate() {
            c.copy_into(&mut buf, m as u32, &t.mips[m], row_pitch(t.fmt, w) as u32)?;
        }
        Ok(buf)
    }

    pub fn xg_detile(data: &[u8], fmt: u32, w: usize, h: usize, mips: usize, tile: i32) -> Result<Vec<Vec<u8>>, String> {
        let c = Computer::new(fmt, w, h, mips, tile)?;
        let (size, _) = c.layout()?;
        let mut buf = data.to_vec();
        buf.resize(buf.len().max(size as usize), 0);
        let mut out = Vec::new();
        for (m, (mw, mh)) in swatch::mip_dims(w, h, mips).into_iter().enumerate() {
            let mut dst = vec![0u8; swatch::mip_size(fmt, mw, mh)];
            c.copy_from(&mut dst, m as u32, &buf, row_pitch(fmt, mw) as u32)?;
            out.push(dst);
        }
        Ok(out)
    }

    fn noise(n: usize, seed: u64) -> Vec<u8> {
        let mut s = seed.wrapping_mul(0x9e3779b97f4a7c15) | 1;
        (0..n)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                (s >> 24) as u8
            })
            .collect()
    }

    fn texture(fmt: u32, w: usize, h: usize, mips: usize, seed: u64) -> Texture {
        let m = swatch::mip_dims(w, h, mips)
            .into_iter()
            .enumerate()
            .map(|(k, (mw, mh))| noise(swatch::mip_size(fmt, mw, mh), seed + k as u64))
            .collect();
        Texture { fmt, w, h, mips: m }
    }

    pub fn run(args: &[String]) -> Result<(), String> {
        let num = |i: usize| -> Result<usize, String> {
            args.get(i)
                .ok_or("missing argument")?
                .parse()
                .map_err(|_| format!("bad number {:?}", args[i]))
        };
        match args.first().map(|s| s.as_str()) {
            Some("layout") => {
                let (f, w, h, m) = (num(1)? as u32, num(2)?, num(3)?, num(4)?);
                let c = Computer::new(f, w, h, m, 14)?;
                let (size, mips) = c.layout()?;
                println!("fmt {f} {w}x{h} mips {m}: {size} bytes");
                for (k, x) in mips.iter().enumerate() {
                    println!(
                        "  mip {k}: offset {:7} size {:7} {}x{} padded {}x{} pitch {} align {} tile {} bankmask {:#x} bankslice {}",
                        x.offset, x.size, x.w, x.h, x.pad_w, x.pad_h, x.pitch_px, x.align, x.tile, x.bank_mask, x.bank_slice
                    );
                }
            }
            Some("map") => {
                let (f, w, h, m, mip) = (num(1)? as u32, num(2)?, num(3)?, num(4)?, num(5)? as u32);
                let c = Computer::new(f, w, h, m, 14)?;
                let (_, mips) = c.layout()?;
                let l = &mips[mip as usize];
                let eb = swatch::block_bytes(f).unwrap_or(4) as u64;
                println!("mip {mip}: base {} (element index = (offset - base) / {eb})", l.offset);
                for y in 0..l.pad_h.min(64) {
                    let row: Vec<String> = (0..l.pad_w.min(64) as u64)
                        .map(|x| format!("{}", (c.offset(mip, x, y) - l.offset) / eb))
                        .collect();
                    println!("{}", row.join(" "));
                }
            }
            Some("bits") => {
                // the byte offset of each single x and y bit, and whether the whole mip is their XOR
                let (f, w, h, m, mip) = (num(1)? as u32, num(2)?, num(3)?, num(4)?, num(5)? as u32);
                let c = Computer::new(f, w, h, m, 14)?;
                let (_, mips) = c.layout()?;
                let l = &mips[mip as usize];
                let base = c.offset(mip, 0, 0);
                let xb: Vec<u64> = (0..32)
                    .take_while(|i| (1u64 << i) < l.pad_w as u64)
                    .map(|i| c.offset(mip, 1 << i, 0) ^ base)
                    .collect();
                let yb: Vec<u64> = (0..32)
                    .take_while(|i| (1u32 << i) < l.pad_h)
                    .map(|i| c.offset(mip, 0, 1 << i) ^ base)
                    .collect();
                println!("mip {mip} base {base:#x} padded {}x{} tile {}", l.pad_w, l.pad_h, l.tile);
                for (i, b) in xb.iter().enumerate() {
                    println!("  x{i}: {b:#x} bits {:?}", (0..40).filter(|k| b >> k & 1 != 0).collect::<Vec<_>>());
                }
                for (i, b) in yb.iter().enumerate() {
                    println!("  y{i}: {b:#x} bits {:?}", (0..40).filter(|k| b >> k & 1 != 0).collect::<Vec<_>>());
                }
                let mut bad = 0u64;
                for y in 0..l.pad_h {
                    for x in 0..l.pad_w as u64 {
                        let mut want = base;
                        for (i, b) in xb.iter().enumerate() {
                            if x >> i & 1 != 0 {
                                want ^= b;
                            }
                        }
                        for (i, b) in yb.iter().enumerate() {
                            if y >> i & 1 != 0 {
                                want ^= b;
                            }
                        }
                        if c.offset(mip, x, y) != want {
                            bad += 1;
                        }
                    }
                }
                println!("  {} elements, {bad} not the XOR of their bits", l.pad_w as u64 * l.pad_h as u64);
            }
            Some("compare") => compare(args.get(1).map(|s| s == "quick").unwrap_or(false))?,
            _ => return Err("usage: xgcheck layout|map|compare ...".into()),
        }
        Ok(())
    }

    /// Every format and size the build writes (BC7 sRGB 512 and 1024 with full chains, BC4 and BC5 64), then a
    /// sweep of other square and oblong sizes and the other formats, tiled and detiled both ways.
    fn compare(quick: bool) -> Result<(), String> {
        let full = |w: usize, h: usize| (w.max(h) as f64).log2() as usize + 1;
        let mut cases: Vec<(u32, usize, usize, usize)> = vec![(99, 512, 512, 10), (99, 1024, 1024, 11), (80, 64, 64, 7), (83, 64, 64, 7)];
        if !quick {
            for &f in &[99u32, 98, 80, 83, 71, 28] {
                for &s in &[4usize, 8, 16, 32, 64, 128, 256, 512, 1024, 2048] {
                    cases.push((f, s, s, full(s, s)));
                    cases.push((f, s, s, 1));
                }
                for &(w, h) in &[(512usize, 256usize), (256, 512), (1024, 512), (64, 256), (2048, 1024), (128, 32)] {
                    cases.push((f, w, h, full(w, h)));
                }
            }
        }
        let (mut ok, mut bad) = (0, 0);
        for (i, &(f, w, h, m)) in cases.iter().enumerate() {
            let t = texture(f, w, h, m, 1000 + i as u64);
            let want = xg_tile(&t, 14)?;
            let got = durango::tile(&t, 14);
            let same_tile = got.as_ref().map(|g| *g == want).unwrap_or(false);
            let back = durango::detile(&want, f, w, h, m, 14);
            let xg_back = xg_detile(&want, f, w, h, m, 14)?;
            let same_detile = back.as_ref().map(|b| b.mips == xg_back && b.mips == t.mips).unwrap_or(false);
            if same_tile && same_detile {
                ok += 1;
            } else {
                bad += 1;
                let at = got
                    .as_ref()
                    .ok()
                    .map(|g| g.iter().zip(&want).position(|(a, b)| a != b).unwrap_or(g.len().min(want.len())));
                println!(
                    "DIFFERS fmt {f} {w}x{h} mips {m}: tile {} (first difference {:?}, {} vs {} bytes), detile {}",
                    same_tile,
                    at,
                    got.as_ref().map(|g| g.len()).unwrap_or(0),
                    want.len(),
                    same_detile
                );
                if let Err(e) = &got {
                    println!("  {e}");
                }
            }
        }
        println!("{ok} of {} cases byte-identical to xg.dll (tiled and detiled), {bad} differ", cases.len());
        if bad == 0 { Ok(()) } else { Err(format!("{bad} cases differ")) }
    }
}
