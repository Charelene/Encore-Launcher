//! Notes shown before Play about other programs and this machine's graphics (the 2026-12-02 digest: #610 Medal, #611 an iGPU with
//! little memory of its own).
//!
//! - **Medal.** The capture hook `medal-hook64-v2.dll` was loaded in both sessions that stopped at `CreateSwapChainForHwnd` with
//!   `E_ACCESSDENIED` (#606, report `d69b4a45c87ba89f`) and absent from the working ones on that PC, so Medal is the likely trigger
//!   (inferred). That stop is at startup, before the game reaches a frame, so the only useful moment to say it is before Play.
//! - **Small unified-memory GPU.** On an Intel UHD iGPU the D3D12 budget filled up (2931 of 2971 MiB) and Azimuth stopped on a command
//!   list close with `E_OUTOFMEMORY` (#496, report `2b864d10bbe2b5e3`); the note gives the settings that stay under the budget. It only
//!   appears when no adapter has much memory of its own, so a laptop with a discrete chip is not warned.
//!
//! The detection (process names, the registry's adapter memory) is separate from the text so both halves are tested without Windows.

/// The adapter class key in the registry, where Windows keeps each display adapter's name and the memory it has of its own.
#[cfg(windows)]
const DISPLAY_CLASS: &str = "SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}";

/// An adapter with less own memory than this (bytes) is the shared-memory case: its memory is the system's RAM.
const OWN_MEMORY_ENOUGH: u64 = 1 << 30;

/// The note when Medal runs. `names` are process exe names as Windows reports them.
pub fn medal_note(names: &[String]) -> Option<String> {
    let medal = names.iter().any(|n| {
        let n = n.to_ascii_lowercase();
        n == "medal.exe" || n == "medalservice.exe" || n == "medaloverlay.exe"
    });
    medal.then(|| {
        "Medal is running. Its capture hook can stop Azimuth at startup with an access-denied swap chain (#606); close Medal, check its tray icon is gone, then press Play.".to_string()
    })
}

/// The note when no adapter has much memory of its own: `adapters` are (name, own memory in bytes). The one with the most own memory is
/// named, so the text matches what the player sees in Windows.
pub fn shared_gpu_note(adapters: &[(String, u64)]) -> Option<String> {
    let (name, own) = adapters.iter().max_by_key(|(_, bytes)| *bytes)?;
    if *own >= OWN_MEMORY_ENOUGH {
        return None;
    }
    let mb = own / (1 << 20);
    Some(format!(
        "This PC's graphics ({name}) has {mb} MB of memory of its own; the rest is system RAM. A heavy setup (1080p, high graphics, many mods) can fill it and stop Azimuth (#496). If that happens, use 720p and low graphics settings, or remove some mods."
    ))
}

/// The notes for this Play: a running Medal, and a graphics chip with little memory of its own. Empty when neither applies.
pub fn pre_play() -> Vec<String> {
    let mut out = Vec::new();
    if let Some(n) = medal_note(&crate::launch::process_names()) {
        out.push(n);
    }
    if let Some(n) = shared_gpu_note(&adapters()) {
        out.push(n);
    }
    out
}

/// (adapter name, memory it has of its own in bytes) for every real display adapter; empty when the registry cannot be read.
#[cfg(windows)]
pub fn adapters() -> Vec<(String, u64)> {
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_QWORD, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
    };
    const NOT_A_GPU: [&str; 7] = [
        "Microsoft Basic",
        "Microsoft Remote",
        "Remote Display",
        "Virtual Display",
        "Parsec",
        "Meta Virtual",
        "IddSample",
    ];
    let w = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let class = w(DISPLAY_CLASS);
    let mut out = Vec::new();
    // SAFETY: registry reads into sized buffers; the opened key is closed here.
    unsafe {
        let mut k: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, class.as_ptr(), 0, KEY_READ, &mut k) != 0 {
            return out;
        }
        for i in 0..64u32 {
            let mut name = [0u16; 64];
            let mut len = name.len() as u32;
            if RegEnumKeyExW(
                k,
                i,
                name.as_mut_ptr(),
                &mut len,
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            ) != 0
            {
                break;
            }
            let sub = String::from_utf16_lossy(&name[..len as usize]);
            if !sub.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let subw = w(&sub);
            let mut desc = [0u16; 512];
            let mut dsize = (desc.len() * 2) as u32;
            let vn = w("DriverDesc");
            if RegGetValueW(
                k,
                subw.as_ptr(),
                vn.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                desc.as_mut_ptr().cast(),
                &mut dsize,
            ) != 0
            {
                continue;
            }
            let n = desc.iter().position(|&c| c == 0).unwrap_or(desc.len());
            let desc = String::from_utf16_lossy(&desc[..n]).trim().to_string();
            if desc.is_empty() || NOT_A_GPU.iter().any(|x| desc.starts_with(x)) {
                continue;
            }
            let mut own: u64 = 0;
            let mut qsize = std::mem::size_of::<u64>() as u32;
            let qn = w("HardwareInformation.qwMemorySize");
            if RegGetValueW(
                k,
                subw.as_ptr(),
                qn.as_ptr(),
                RRF_RT_REG_QWORD,
                std::ptr::null_mut(),
                (&mut own as *mut u64).cast(),
                &mut qsize,
            ) != 0
                || qsize != std::mem::size_of::<u64>() as u32
            {
                own = 0;
            }
            if !out.iter().any(|(d, _): &(String, u64)| d == &desc) {
                out.push((desc, own));
            }
        }
        RegCloseKey(k);
    }
    out
}

#[cfg(not(windows))]
pub fn adapters() -> Vec<(String, u64)> {
    Vec::new() // Proton reports no Windows registry: no note
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn medal_is_named_when_it_runs() {
        assert!(medal_note(&["explorer.exe".into(), "chrome.exe".into()]).is_none());
        for name in ["Medal.exe", "medalservice.exe", "MEDAL.EXE"] {
            let note = medal_note(&[name.into()]).expect(name);
            assert!(note.contains("#606") && note.contains("close Medal"), "{note}");
        }
    }

    #[test]
    fn a_chip_with_memory_of_its_own_is_not_warned() {
        let discrete = [("NVIDIA GeForce RTX 4050 Laptop GPU".to_string(), 6 << 30)];
        assert!(shared_gpu_note(&discrete).is_none());
        // a laptop with its own chip next to an iGPU is not the shared-memory case either: the game uses the chip
        let both = [
            ("Intel(R) UHD Graphics".to_string(), 128 << 20),
            ("NVIDIA GeForce RTX 4050 Laptop GPU".to_string(), 6 << 30),
        ];
        assert!(shared_gpu_note(&both).is_none());
        assert!(shared_gpu_note(&[]).is_none());
    }

    #[test]
    fn an_adapter_with_little_memory_of_its_own_is_named_with_its_figures() {
        let igpu = [("Intel(R) UHD Graphics".to_string(), 128 << 20)];
        let note = shared_gpu_note(&igpu).expect("an iGPU");
        assert!(
            note.contains("Intel(R) UHD Graphics") && note.contains("128 MB") && note.contains("#496"),
            "{note}"
        );
        // nothing read for that value (an old driver keeps no qwMemorySize): still the shared-memory case
        let unknown = [("Intel(R) UHD Graphics".to_string(), 0)];
        assert!(shared_gpu_note(&unknown).is_some());
    }
}
