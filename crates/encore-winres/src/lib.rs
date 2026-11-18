//! The Windows resources of Encore's exes, for their build scripts: the icon (assets/encore.ico, made by tools/icon from
//! assets/fh2mp-color-E.svg) and the version block that Explorer's Details tab and the installer read. Other targets get nothing.
//! Everything is read when the build script runs, not when it is compiled: a target folder shared by two checkouts keeps one compiled
//! script for both.

use std::path::Path;

/// Embeds the resources into the exe being built. `internal`: the exe's own name (`encore-launcher`, `encore-stub`).
pub fn embed(internal: &str) {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
    let ico = Path::new(&manifest).join("../../assets/encore.ico");
    println!("cargo:rerun-if-changed={}", ico.display());
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = std::env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION");
    let ico = std::fs::canonicalize(&ico).expect("assets/encore.ico");
    let ico = ico.to_string_lossy().replace('\\', "/");
    let ico = ico.strip_prefix("//?/").unwrap_or(&ico);
    let out = Path::new(&std::env::var("OUT_DIR").expect("OUT_DIR")).join("encore.rc");
    std::fs::write(&out, rc(ico, &version, internal)).expect("encore.rc");
    embed_resource::compile(&out, embed_resource::NONE)
        .manifest_required()
        .expect("the resource compiles");
}

/// The resource script: icon 1 and the version block of `version` (X.Y.Z[-rcN], numeric as X,Y,Z,0).
pub fn rc(ico: &str, version: &str, internal: &str) -> String {
    let mut parts: Vec<u16> = version.split(['.', '-']).take(3).map(|p| p.parse().unwrap_or(0)).collect();
    parts.resize(4, 0);
    let numeric = parts.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
    format!(
        r#"#include <winver.h>
1 ICON "{ico}"
1 VERSIONINFO
FILEVERSION {numeric}
PRODUCTVERSION {numeric}
FILEOS VOS_NT_WINDOWS32
FILETYPE VFT_APP
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "FH2MP"
      VALUE "FileDescription", "Encore"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "{internal}"
      VALUE "OriginalFilename", "{internal}.exe"
      VALUE "ProductName", "Encore"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 0x04B0
  END
END
"#
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_version_block_takes_the_crates_version() {
        let rc = super::rc("C:/a/encore.ico", "2.1.0-rc3", "encore-stub");
        assert!(rc.contains("FILEVERSION 2,1,0,0") && rc.contains(r#"VALUE "FileVersion", "2.1.0-rc3""#));
        assert!(rc.contains(r#"VALUE "OriginalFilename", "encore-stub.exe""#));
    }
}
