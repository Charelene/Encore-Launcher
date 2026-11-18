// The Windows exe's resources: the icon (assets/encore.ico, made by tools/icon from assets/fh2mp-color-E.svg) and the version block that
// Explorer's Details tab and the installer read. Other targets get nothing.
use std::path::Path;

fn main() {
    // read when the script runs, not baked in when it is compiled: a target folder shared by two checkouts keeps one compiled script
    let ico = Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../assets/encore.ico");
    println!("cargo:rerun-if-changed={}", ico.display());
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let mut parts: Vec<u16> = version.split(['.', '-']).take(3).map(|p| p.parse().unwrap_or(0)).collect();
    parts.resize(4, 0);
    let numeric = parts.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
    let ico = std::fs::canonicalize(&ico).expect("assets/encore.ico");
    let ico = ico.to_string_lossy().replace('\\', "/");
    let ico = ico.strip_prefix("//?/").unwrap_or(&ico);
    let rc = format!(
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
      VALUE "InternalName", "encore-launcher"
      VALUE "OriginalFilename", "encore-launcher.exe"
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
    );
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("encore.rc");
    std::fs::write(&out, rc).unwrap();
    embed_resource::compile(&out, embed_resource::NONE).manifest_required().unwrap();
}
