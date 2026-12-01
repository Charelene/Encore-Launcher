//! Compiles the in-game Guide's C++ (guide/src: the Guide, its pages, fonts, themes, net.cpp's worker, the chat link) with Dear ImGui
//! 1.92.9b's core (guide/third_party/imgui, MIT, Omar Cornut) and the dash's host for it (guide/src/dash_host.cpp) into one static
//! library, as guide/build.sh compiles them for FH2MPGuide.dll: the same flags and defines. What only a game needs stays out
//! (overlay.cpp's hooks, Direct3D 12's backend, d3dcompile.cpp, probe.cpp, sysui.cpp, join.cpp, voice.cpp).
//! Google's Material Icons font (guide/third_party/material-icons, Apache-2.0) is embedded as build.sh's objcopy embeds it: its bytes
//! between `_binary_MaterialIcons_Regular_ttf_start` and `_end` (an `.incbin` into the read-only data of COFF on Windows, ELF on Linux,
//! Mach-O's `__TEXT,__const` on macOS, where a C name takes one more leading underscore).
//! Windows: the MinGW g++ of the GNU toolchain, libstdc++ and winpthread linked statically, so encore-launcher.exe needs no MinGW DLL.
//! Linux: the system's g++ (CXX or cc's own choice), libstdc++ linked statically where the compiler has libstdc++.a (the AppImage then
//! needs none of the system's), else the system's libstdc++.so.
//! macOS: Apple's clang++ (the Xcode Command Line Tools) and the system's libc++.
//! `ENCORE_GUIDE_NO_CXX=1` compiles nothing (a check of the Rust side without a C++ compiler for the target, e.g.
//! `cargo check --target x86_64-unknown-linux-gnu` on Windows); a build that links then fails for want of the guide_host_* functions.
//! Cross-checking for another system without a C++ compiler for it is skipped the same way, with a warning.

use std::path::{Path, PathBuf};
use std::process::Command;

const SOURCES: &[&str] = &[
    "guide.cpp",
    "theme.cpp",
    "theme_page.cpp",
    "voice_page.cpp",
    "notify_page.cpp",
    "encore_look.cpp",
    "community.cpp",
    "lobbies.cpp",
    "messages.cpp",
    "achievements.cpp",
    "assets.cpp",
    "gfx.cpp",
    "net.cpp",
    "chatlink.cpp",
    "port.cpp",
    "dash_host.cpp",
];

fn main() {
    println!("cargo:rerun-if-env-changed=ENCORE_GUIDE_NO_CXX");
    println!("cargo:rerun-if-changed=build.rs");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let windows = os == "windows";
    let macos = os == "macos";
    if !windows && !macos && os != "linux" {
        println!("cargo:warning=encore-guide: the Guide is built for Windows, Linux and macOS only; nothing compiled for {os}");
        return;
    }
    if std::env::var_os("ENCORE_GUIDE_NO_CXX").is_some_and(|v| !v.is_empty() && v != "0") {
        println!("cargo:warning=encore-guide: ENCORE_GUIDE_NO_CXX is set: the Guide's C++ is not compiled (nothing will link)");
        return;
    }
    // crates/encore-guide -> the repository's guide/ (no canonicalize: g++ does not take Windows' \\?\ paths). Read when the script runs,
    // not baked in when it is compiled: a target folder shared by two checkouts keeps one compiled script (hotfix-2.0.1's build scripts)
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
    let manifest = Path::new(&manifest_dir);
    let guide = manifest.parent().and_then(Path::parent).expect("the repository").join("guide");
    let src = guide.join("src");
    let third = guide.join("third_party");
    let imgui = third.join("imgui");
    // the FH2 Mod Platform's API header (Trinculo54, MIT) has one master copy: the Paddock submodule (paddock/third_party/fh2-mod-platform)
    let platform = guide
        .parent()
        .expect("the repository")
        .join("paddock")
        .join("third_party")
        .join("fh2-mod-platform");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));

    // the icon font's bytes, as `objcopy -I binary` names them (assets.cpp reads them)
    let ttf = third.join("material-icons").join("MaterialIcons-Regular.ttf");
    let icons = out.join("icons.cpp");
    let asm_path = ttf.display().to_string().replace('\\', "/");
    let section = if windows {
        r#".section .rdata,\"dr\"\n"#
    } else if macos {
        r#".section __TEXT,__const\n"#
    } else {
        r#".section .rodata,\"a\"\n"#
    };
    // the assembler's name for assets.cpp's extern "C" arrays
    let sym = if macos {
        "__binary_MaterialIcons_Regular_ttf"
    } else {
        "_binary_MaterialIcons_Regular_ttf"
    };
    std::fs::write(
        &icons,
        format!(
            "// Material Icons (Apache-2.0, Google), embedded as guide/build.sh's objcopy embeds it\n\
             __asm__(\"{section}\"\n\
             \".global {sym}_start\\n\"\n\
             \".global {sym}_end\\n\"\n\
             \"{sym}_start:\\n\"\n\
             \".incbin \\\"{asm_path}\\\"\\n\"\n\
             \"{sym}_end:\\n\"\n\
             \".text\\n\");\n"
        ),
    )
    .expect("icons.cpp");

    let mut b = cc::Build::new();
    b.cpp(true)
        .cpp_link_stdlib(None)
        .opt_level(2)
        .debug(false)
        .warnings(false)
        .flag("-std=c++17")
        .include(&src)
        .include(guide.join("include"));
    for dir in [imgui.clone(), platform.clone(), third.join("stb")] {
        if macos {
            // only for #include "…": macOS's file names ignore case, and libc++'s #include <version> would find these folders' VERSION
            b.flag("-iquote").flag(dir);
        } else {
            b.include(dir);
        }
    }
    if windows {
        b.define("WIDL_EXPLICIT_AGGREGATE_RETURNS", None).define("NOMINMAX", None);
    } else {
        b.flag("-pthread");
    }
    for s in SOURCES {
        b.file(src.join(s));
    }
    for s in ["imgui.cpp", "imgui_draw.cpp", "imgui_tables.cpp", "imgui_widgets.cpp"] {
        b.file(imgui.join(s));
    }
    b.file(&icons);
    let compiler = match b.try_get_compiler() {
        Ok(c) if Command::new(c.path()).arg("--version").output().is_ok_and(|o| o.status.success()) => c,
        found => {
            let target = std::env::var("TARGET").unwrap_or_default();
            if !windows && std::env::var("HOST").is_ok_and(|h| h != target) {
                println!(
                    "cargo:warning=encore-guide: no C++ compiler for {target} on this system (set CXX_{}): the Guide's C++ is not compiled \
                     (nothing will link)",
                    target.replace('-', "_")
                );
                return;
            }
            panic!(
                "encore-guide needs a C++ compiler for the Guide ({}): g++ (Windows: MSYS2 mingw64; Linux: build-essential or gcc-c++) or \
                 clang++ (macOS: the Xcode Command Line Tools)",
                found.map(|c| c.path().display().to_string()).unwrap_or_else(|e| e.to_string())
            );
        }
    };
    b.compile("encore_guide_host");

    if windows {
        // libstdc++ (and the winpthread it uses) from the compiler's own folder, statically
        for lib in ["libstdc++.a", "libwinpthread.a"] {
            if let Some(dir) = lib_dir(compiler.path(), lib) {
                println!("cargo:rustc-link-search=native={}", dir.display());
            }
        }
        println!("cargo:rustc-link-lib=static:-bundle=stdc++");
        println!("cargo:rustc-link-lib=static:-bundle=winpthread");
        // what g++ links by default and rustc does not (it links with -nodefaultlibs): Dear ImGui's default shell and IME functions
        for lib in [
            "winhttp", "ws2_32", "ole32", "user32", "gdi32", "shell32", "imm32", "advapi32", "kernel32",
        ] {
            println!("cargo:rustc-link-lib=dylib={lib}");
        }
    } else if macos {
        println!("cargo:rustc-link-lib=dylib=c++");
    } else if let Some(dir) = lib_dir(compiler.path(), "libstdc++.a") {
        println!("cargo:rustc-link-search=native={}", dir.display());
        println!("cargo:rustc-link-lib=static:-bundle=stdc++");
    } else {
        println!("cargo:warning=encore-guide: the compiler has no libstdc++.a: linked with the system's libstdc++.so");
        println!("cargo:rustc-link-lib=dylib=stdc++");
    }
    println!("cargo:rerun-if-changed={}", src.display());
    println!("cargo:rerun-if-changed={}", guide.join("include").display());
    println!("cargo:rerun-if-changed={}", imgui.display());
    println!("cargo:rerun-if-changed={}", platform.display());
    println!("cargo:rerun-if-changed={}", ttf.display());
}

/// The folder the compiler finds `lib` in (`g++ -print-file-name=<lib>`), when it has it.
fn lib_dir(compiler: &Path, lib: &str) -> Option<PathBuf> {
    let o = Command::new(compiler).arg(format!("-print-file-name={lib}")).output().ok()?;
    let p = PathBuf::from(String::from_utf8_lossy(&o.stdout).trim());
    // an unknown library is printed back as its bare name
    p.is_absolute().then(|| p.parent().map(Path::to_path_buf)).flatten()
}
