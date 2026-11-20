//! Xbox controllers through XInput, loaded from Windows at run time (xinput1_4.dll, else xinput9_1_0.dll), so
//! nothing extra is linked. The first connected controller is read each frame.

#[derive(Clone, Copy, Default, Debug)]
pub struct State {
    pub buttons: u16,
    pub lt: f32,
    pub rt: f32,
    pub lx: f32,
    pub ly: f32,
    pub rx: f32,
    pub ry: f32,
}

pub const DPAD_UP: u16 = 0x0001;
pub const DPAD_DOWN: u16 = 0x0002;
pub const DPAD_LEFT: u16 = 0x0004;
pub const DPAD_RIGHT: u16 = 0x0008;
pub const LB: u16 = 0x0100;
pub const A: u16 = 0x1000;
pub const B: u16 = 0x2000;
/// The right stick's click.
pub const RS: u16 = 0x0080;

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Default)]
    pub struct Gamepad {
        pub buttons: u16,
        pub lt: u8,
        pub rt: u8,
        pub lx: i16,
        pub ly: i16,
        pub rx: i16,
        pub ry: i16,
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct XState {
        pub packet: u32,
        pub pad: Gamepad,
    }

    pub type GetState = unsafe extern "system" fn(u32, *mut XState) -> u32;

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryA(name: *const u8) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    }

    pub fn load() -> Option<GetState> {
        for dll in [&b"xinput1_4.dll\0"[..], &b"xinput9_1_0.dll\0"[..], &b"xinput1_3.dll\0"[..]] {
            // SAFETY: null-terminated names; the function pointer has XInputGetState's documented signature.
            unsafe {
                let m = LoadLibraryA(dll.as_ptr());
                if m.is_null() {
                    continue;
                }
                let f = GetProcAddress(m, c"XInputGetState".as_ptr().cast());
                if !f.is_null() {
                    return Some(std::mem::transmute::<*mut c_void, GetState>(f));
                }
            }
        }
        None
    }
}

pub struct Pad {
    #[cfg(windows)]
    get: Option<sys::GetState>,
    /// Which user index to read; rescanned while none answers.
    #[cfg(windows)]
    user: u32,
    #[cfg(windows)]
    idle: u32,
}

impl Default for Pad {
    fn default() -> Pad {
        Pad::new()
    }
}

impl Pad {
    pub fn new() -> Pad {
        Pad {
            #[cfg(windows)]
            get: sys::load(),
            #[cfg(windows)]
            user: 0,
            #[cfg(windows)]
            idle: 0,
        }
    }

    /// The controller's state, or None when none is connected.
    pub fn poll(&mut self) -> Option<State> {
        #[cfg(windows)]
        {
            let get = self.get?;
            // Probe the other user slots now and then while nothing answers (a miss costs a little).
            for _ in 0..4 {
                let mut s = sys::XState::default();
                // SAFETY: `s` is a valid XINPUT_STATE.
                if unsafe { get(self.user, &mut s) } == 0 {
                    let stick = |v: i16| {
                        let v = v as f32 / 32767.0;
                        if v.abs() < 0.24 {
                            0.0
                        } else {
                            v.clamp(-1.0, 1.0)
                        }
                    };
                    return Some(State {
                        buttons: s.pad.buttons,
                        lt: s.pad.lt as f32 / 255.0,
                        rt: s.pad.rt as f32 / 255.0,
                        lx: stick(s.pad.lx),
                        ly: stick(s.pad.ly),
                        rx: stick(s.pad.rx),
                        ry: stick(s.pad.ry),
                    });
                }
                self.idle += 1;
                if !self.idle.is_multiple_of(60) {
                    return None;
                }
                self.user = (self.user + 1) % 4;
            }
            None
        }
        #[cfg(not(windows))]
        {
            None
        }
    }
}
