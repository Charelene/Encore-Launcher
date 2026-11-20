//! xurdump: the Xbox 360 dashboard's UI files, read from a dump on this PC (nothing from a console is in this repository).
//!
//!   xurdump pack <dump> <out> --ffmpeg <exe> Encore's 360 asset pack: pictures, decoded sounds, the cue table, manifest.json, pack.zip
//!   xurdump avatar-pack <dump> <out> --toc <AvatarAssetPack.toc> [--ffmpeg <exe>] [--modules <dir>]
//!                                           Encore's avatar pack: what the avatar editor reads (encore_avatar::pack), manifest, zip
//!   xurdump hd <pack> <out> --dump <dump>   a built pack copied with crisp copies of its flat icons and the pictures made for Encore
//!                                           (from <dump>) added, manifest and zip anew
//!   xurdump xact <file> <out-dir>           the XACT sound and wave bank inside a file: one .xma per simple cue, named after it
//!   xurdump xex <module.xex> <out-dir>      an unencrypted XEX2 module: its memory image and every UI pack among its resources
//!   xurdump xzp <file> <out-dir>            every XUIZ pack inside a file (an unpacked XEX image holds several), extracted
//!   xurdump xus <file.xus>                  a string table, one string per line (with its id when the table has them)
//!   xurdump xur <file.xur> [--json]         a scene: its element tree with each element's own properties
//!
//! Formats: XUIZ and XUIS as Trinculo54's XB360_DASH documents them (XZP/xzp_extract.py); XUR version 8 as SGCSam's XUIHelper reads
//! it (GPL-3.0), with the class schema from XUIHelper's V8 extension XMLs in `tools/xur/schema` (`--schema <dir>` for another copy).

mod avatar;
mod hd;
mod pack;
mod schema;
mod xact;
mod xex;
mod xur;
mod xzp;

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let schema_dir = args
        .iter()
        .position(|a| a == "--schema")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("schema"));
    let opt = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1)).map(PathBuf::from);
    let r = match args.first().map(String::as_str) {
        Some("xzp") if args.len() >= 3 => xzp::extract_all(&PathBuf::from(&args[1]), &PathBuf::from(&args[2])),
        Some("xact") if args.len() >= 3 => xact::extract(&PathBuf::from(&args[1]), &PathBuf::from(&args[2])),
        Some("pack") if args.len() >= 3 => {
            let ffmpeg = args
                .iter()
                .position(|a| a == "--ffmpeg")
                .and_then(|i| args.get(i + 1))
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("ffmpeg"));
            pack::build(&PathBuf::from(&args[1]), &PathBuf::from(&args[2]), &ffmpeg)
        }
        Some("avatar-pack") if args.len() >= 3 => match opt("--toc") {
            Some(toc) => {
                let dump = PathBuf::from(&args[1]);
                let modules = opt("--modules").unwrap_or_else(|| dump.join("all").join("x"));
                let ffmpeg = opt("--ffmpeg").unwrap_or_else(|| PathBuf::from("ffmpeg"));
                avatar::build(&dump, &modules, &toc, &PathBuf::from(&args[2]), &ffmpeg)
            }
            None => Err("avatar-pack needs --toc <AvatarAssetPack.toc> (the stock asset pack is not in a dashboard dump)".into()),
        },
        Some("hd") if args.len() >= 3 => match args.iter().position(|a| a == "--dump").and_then(|i| args.get(i + 1)) {
            Some(dump) => pack::hd(&PathBuf::from(&args[1]), &PathBuf::from(&args[2]), &PathBuf::from(dump)),
            None => Err("hd needs --dump <dump> (the pictures made for Encore come from it)".into()),
        },
        Some("xex") if args.len() >= 3 => xex::extract(&PathBuf::from(&args[1]), &PathBuf::from(&args[2])),
        Some("xus") if args.len() >= 2 => xzp::print_xus(&PathBuf::from(&args[1])),
        Some("xur") if args.len() >= 2 => schema::Schema::load(&schema_dir).and_then(|s| {
            let data = std::fs::read(&args[1]).map_err(|e| format!("{}: {e}", args[1]))?;
            let x = xur::parse(&data, &s)?;
            if args.iter().any(|a| a == "--json") {
                println!("{}", serde_json::to_string_pretty(&x.to_json()).unwrap());
            } else {
                x.print();
            }
            Ok(())
        }),
        _ => {
            Err("usage: xurdump pack <dump> <out> [--ffmpeg <exe>] | avatar-pack <dump> <out> --toc <AvatarAssetPack.toc> [--ffmpeg <exe>] [--modules <dir>] | hd <pack> <out> --dump <dump> | xact <file> <out-dir> | xex <module.xex> <out-dir> | xzp <file> <out-dir> | xus <file.xus> | xur <file.xur> [--json] [--schema <dir>]".into())
        }
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

pub fn sha256_hex(b: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}
