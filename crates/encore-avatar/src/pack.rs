//! The avatar pack: what the editor reads, built from a 17559 dump on this PC by `xurdump avatar-pack`. Microsoft's files never go
//! in this repository or in Encore's download: players get the pack from the FH2MP mirror, pinned by its manifest
//! (encore_core::x360::AVATAR). Its files by name:
//!
//!   AvatarAssetPack.toc               the stock asset pack
//!   media/<file>                      AvatarEditor.xex's MEDIA: Strings.xus, the editor's animations (*.MsLiveAvatarAsset), its pictures
//!   sounds/<name>.wav                 the editor's sounds and music (MEDIA/*.xma) decoded at pack time, 16-bit PCM at their own rate
//!   presets/avatar_metadataNN.bin     Guide.AvatarMiniCreator's 12 preset manifests
//!   pictures/dash/<file>              the dashboard's button legend pictures the editor's legend draws
//!   tables/skeleton.bin               XAM's skeleton record (0x81633d98, 0x21a bytes, skeleton::parse)
//!   tables/random.json                XAM's random-avatar tables (random::Tables)
//!   tables/palettes.json              AvatarEditor.xex's colour tables (0x92051f30, 18 pointer/count pairs)
//!   tables/steps.json                 its body size steps (0x92051a70: width, height)
//!   tables/pictures.json              its picture table (0x92002558): name -> (file, made with shader_unselected_icons)
//!
//! No executable goes in: `cut` reads the tables out of the two images and checks that what it writes reads back the same.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

pub const TOC: &str = "AvatarAssetPack.toc";
pub const MEDIA: &str = "media/";
pub const SOUNDS: &str = "sounds/";
pub const PRESETS: &str = "presets/";
pub const DASH_PICTURES: &str = "pictures/dash/";
pub const SKELETON: &str = "tables/skeleton.bin";
pub const RANDOM: &str = "tables/random.json";
pub const PALETTES: &str = "tables/palettes.json";
pub const STEPS: &str = "tables/steps.json";
pub const PICTURES: &str = "tables/pictures.json";

/// The number of preset manifests (`presets/avatar_metadata00.bin` ..).
pub const PRESET_COUNT: usize = 12;

/// A pack's files by name. Names use `/` and are matched without regard to case, as the console's file system does (the picture
/// table names `Legend_A.png` where MEDIA holds `legend_a.png`, and so on).
pub trait Files: Send + Sync {
    fn read(&self, name: &str) -> Option<Vec<u8>>;
    /// Every file's name as the pack has it, sorted.
    fn names(&self) -> Vec<String>;
}

/// A pack folder on this PC (development: `avedit --pack <dir>`). Its manifest.json and pack.zip are not files of the pack.
pub struct Folder {
    dir: PathBuf,
    /// lower-case name -> name
    names: HashMap<String, String>,
}

impl Folder {
    pub fn open(dir: &Path) -> Result<Folder, String> {
        let mut found = Vec::new();
        walk(dir, dir, &mut found);
        let names: HashMap<String, String> = found
            .into_iter()
            .filter(|n| n != "manifest.json" && n != "pack.zip")
            .map(|n| (n.to_lowercase(), n))
            .collect();
        if !names.contains_key(&TOC.to_lowercase()) {
            return Err(format!(
                "{} is not an avatar pack (it has no {TOC}; `xurdump avatar-pack` builds one)",
                dir.display()
            ));
        }
        Ok(Folder {
            dir: dir.to_path_buf(),
            names,
        })
    }
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(root, &p, out);
        } else if let Ok(rel) = p.strip_prefix(root) {
            let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
            out.push(parts.join("/"));
        }
    }
}

impl Files for Folder {
    fn read(&self, name: &str) -> Option<Vec<u8>> {
        std::fs::read(self.dir.join(self.names.get(&name.to_lowercase())?)).ok()
    }
    fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.names.values().cloned().collect();
        v.sort();
        v
    }
}

/// A file the pack must have.
pub fn need(files: &dyn Files, name: &str) -> Result<Vec<u8>, String> {
    files.read(name).ok_or_else(|| format!("the avatar pack has no {name}"))
}

/// One of the pack's tables.
pub fn table<T: serde::de::DeserializeOwned>(files: &dyn Files, name: &str) -> Result<T, String> {
    serde_json::from_slice(&need(files, name)?).map_err(|e| format!("{name} in the avatar pack does not read: {e}"))
}

/// XAM's image base (xam.xex.image is its memory image).
pub const XAM_BASE: u32 = 0x815f_0000;
/// AvatarEditor.xex's image base.
pub const EDITOR_BASE: u32 = 0x9200_0000;
/// XAM's skeleton record.
const SKELETON_AT: u32 = 0x8163_3d98;
const SKELETON_LEN: usize = 0x21a;

/// XAM's skeleton record, as skeleton::parse reads it.
pub fn skeleton_record(xam: &[u8]) -> Result<&[u8], String> {
    let o = (SKELETON_AT - XAM_BASE) as usize;
    xam.get(o..o + SKELETON_LEN)
        .ok_or_else(|| "XAM image too short for the skeleton".to_string())
}

fn be32(d: &[u8], o: usize) -> Option<u32> {
    d.get(o..o + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// (pointer, count) pairs at `at` in AvatarEditor.xex's image, read as arrays of big-endian u32.
fn editor_tables(img: &[u8], at: u32, n: usize) -> Result<Vec<Vec<u32>>, String> {
    let mut out = Vec::new();
    for k in 0..n {
        let o = (at - EDITOR_BASE) as usize + 8 * k;
        let (p, c) = (
            be32(img, o).ok_or("table past the image")?,
            be32(img, o + 4).ok_or("table past the image")?,
        );
        if p == 0 {
            out.push(Vec::new());
            continue;
        }
        let po = p.checked_sub(EDITOR_BASE).ok_or("table pointer below the image")? as usize;
        let v: Option<Vec<u32>> = (0..c as usize).map(|i| be32(img, po + 4 * i)).collect();
        out.push(v.ok_or("table entries past the image")?);
    }
    Ok(out)
}

/// The editor's colour tables (0x92051F30: 18 pointer/count pairs).
pub fn palettes(editor: &[u8]) -> Result<Vec<Vec<u32>>, String> {
    editor_tables(editor, 0x9205_1f30, 18)
}

/// The editor's body size steps (0x92051A70: two pointer/count pairs, -1 .. 1 in five steps): width, height.
pub fn steps(editor: &[u8]) -> Result<[Vec<f32>; 2], String> {
    let st = editor_tables(editor, 0x9205_1a70, 2)?;
    Ok([
        st[0].iter().map(|&v| f32::from_bits(v)).collect(),
        st[1].iter().map(|&v| f32::from_bits(v)).collect(),
    ])
}

fn utf16_at(img: &[u8], at: u32) -> Option<String> {
    let mut o = at.checked_sub(EDITOR_BASE)? as usize;
    let mut s = Vec::new();
    loop {
        let c = u16::from_be_bytes([*img.get(o)?, *img.get(o + 1)?]);
        if c == 0 {
            break;
        }
        s.push(c);
        o += 2;
    }
    String::from_utf16(&s).ok()
}

/// The editor's picture table at 0x92002558: (name, source file, made with shader_unselected_icons) x 193, by lower-case name.
pub fn pictures(editor: &[u8]) -> BTreeMap<String, (String, bool)> {
    let mut out = BTreeMap::new();
    for k in 0..193usize {
        let o = (0x9200_2558 - EDITOR_BASE) as usize + 12 * k;
        let (Some(a), Some(b), Some(f)) = (be32(editor, o), be32(editor, o + 4), be32(editor, o + 8)) else {
            break;
        };
        if let (Some(name), Some(src)) = (utf16_at(editor, a), utf16_at(editor, b)) {
            out.insert(name.to_lowercase(), (src, f != 0));
        }
    }
    out
}

/// The pack's table files, read out of XAM's and AvatarEditor.xex's images. Each is read back and compared with what the images
/// give, so the editor reads from the pack exactly what it read from the images.
pub fn cut(xam: &[u8], editor: &[u8]) -> Result<Vec<(&'static str, Vec<u8>)>, String> {
    fn json<T: serde::Serialize + serde::de::DeserializeOwned + PartialEq>(name: &str, v: &T) -> Result<Vec<u8>, String> {
        let mut b = serde_json::to_vec(v).map_err(|e| format!("{name}: {e}"))?;
        b.push(b'\n');
        let back: T = serde_json::from_slice(&b).map_err(|e| format!("{name} does not read back: {e}"))?;
        if back != *v {
            return Err(format!("{name} reads back different"));
        }
        Ok(b)
    }
    let sk = skeleton_record(xam)?.to_vec();
    crate::skeleton::parse(&sk)?;
    let random = crate::random::Tables::read(xam)?;
    Ok(vec![
        (SKELETON, sk),
        (RANDOM, json(RANDOM, &random)?),
        (PALETTES, json(PALETTES, &palettes(editor)?)?),
        (STEPS, json(STEPS, &steps(editor)?)?),
        (PICTURES, json(PICTURES, &pictures(editor))?),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An image with a (pointer, count) pair at `at` naming `words`, laid out the way the editor's image has its tables.
    fn image_with_table(at: u32, words: &[u32]) -> Vec<u8> {
        let mut img = vec![0u8; 0x6_0000];
        let table = 0x9205_8000u32;
        let o = (at - EDITOR_BASE) as usize;
        img[o..o + 4].copy_from_slice(&table.to_be_bytes());
        img[o + 4..o + 8].copy_from_slice(&(words.len() as u32).to_be_bytes());
        for (i, w) in words.iter().enumerate() {
            let p = (table - EDITOR_BASE) as usize + 4 * i;
            img[p..p + 4].copy_from_slice(&w.to_be_bytes());
        }
        img
    }

    #[test]
    fn steps_read_as_floats() {
        let img = image_with_table(0x9205_1a70, &[(-1.0f32).to_bits(), (-0.5f32).to_bits(), 0f32.to_bits()]);
        let s = steps(&img).unwrap();
        assert_eq!(s[0], vec![-1.0, -0.5, 0.0]);
        assert!(s[1].is_empty());
    }

    #[test]
    fn folder_matches_names_without_case() {
        let dir = std::env::temp_dir().join(format!("encore-avatar-pack-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("media")).unwrap();
        std::fs::write(dir.join(TOC), b"toc").unwrap();
        std::fs::write(dir.join("media/legend_a.png"), b"png").unwrap();
        std::fs::write(dir.join("manifest.json"), b"{}").unwrap();
        let f = Folder::open(&dir).unwrap();
        assert_eq!(f.read("media/Legend_A.png").as_deref(), Some(&b"png"[..]));
        assert_eq!(f.names(), vec![TOC.to_string(), "media/legend_a.png".to_string()]);
        assert!(f.read("manifest.json").is_none());
        let _ = std::fs::remove_dir_all(&dir);
        assert!(Folder::open(&dir).is_err());
    }
}
