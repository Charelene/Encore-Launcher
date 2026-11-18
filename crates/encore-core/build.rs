// Embeds every locales/<locale>/*.ftl of the repository (English and whatever Crowdin has brought back), so a new translation is in the
// next build without touching code.
use std::fmt::Write as _;
use std::path::Path;

fn main() {
    // read when the script runs, not baked in when it is compiled: a target folder shared by two checkouts keeps one compiled script
    let root = Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../locales");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut out = String::from(
        "/// (locale, file name, Fluent text) of every locale folder in the repository.\npub static LOCALES: &[(&str, &str, &str)] = &[\n",
    );
    let mut dirs: Vec<_> = std::fs::read_dir(&root)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect())
        .unwrap_or_default();
    dirs.sort();
    for dir in dirs {
        println!("cargo:rerun-if-changed={}", dir.display());
        let locale = dir.file_name().unwrap().to_string_lossy().into_owned();
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .map(|rd| rd.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        files.sort();
        for f in files.into_iter().filter(|f| f.extension().is_some_and(|e| e == "ftl")) {
            println!("cargo:rerun-if-changed={}", f.display());
            let name = f.file_name().unwrap().to_string_lossy().into_owned();
            let abs = std::fs::canonicalize(&f).unwrap();
            writeln!(out, "    ({locale:?}, {name:?}, include_str!({:?})),", abs.display().to_string()).unwrap();
        }
    }
    out.push_str("];\n");
    std::fs::write(Path::new(&std::env::var("OUT_DIR").unwrap()).join("locales.rs"), out).unwrap();
}
