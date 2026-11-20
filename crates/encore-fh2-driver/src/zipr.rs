//! Reading the games' zips (a file, or `<zip>::<member>`), as avd/util.go does: member names matched without
//! regard to case, `\` read as `/`.

use std::fs::File;
use std::io::Read;
use std::path::Path;

pub struct Zip {
    z: zip::ZipArchive<File>,
    path: String,
}

impl Zip {
    pub fn open(path: impl AsRef<Path>) -> Result<Zip, String> {
        let p = path.as_ref();
        let f = File::open(p).map_err(|e| format!("{}: {e}", p.display()))?;
        let z = zip::ZipArchive::new(f).map_err(|e| format!("{}: {e}", p.display()))?;
        Ok(Zip {
            z,
            path: p.display().to_string(),
        })
    }

    /// Member names in the zip's order.
    pub fn names(&self) -> Vec<String> {
        (0..self.z.len())
            .map(|i| self.z.name_for_index(i).and_then(|s| s.ok()).map(|s| s.to_string()).unwrap_or_default())
            .collect()
    }

    pub fn read_index(&mut self, i: usize) -> Result<Vec<u8>, String> {
        let mut f = self.z.by_index(i).map_err(|e| format!("{}: {e}", self.path))?;
        READ.fetch_add(f.compressed_size(), std::sync::atomic::Ordering::Relaxed);
        let mut out = Vec::with_capacity(f.size() as usize);
        f.read_to_end(&mut out).map_err(|e| format!("{}: member {i}: {e}", self.path))?;
        Ok(out)
    }

    /// The first member named `member` (case and slashes aside).
    pub fn read(&mut self, member: &str) -> Result<Vec<u8>, String> {
        let want = member.replace('\\', "/").to_lowercase();
        for (i, n) in self.names().iter().enumerate() {
            if n.to_lowercase() == want || n.replace('\\', "/").to_lowercase() == want {
                return self.read_index(i);
            }
        }
        Err(format!("{}: no member {member}", self.path))
    }
}

pub fn read_member(zip: impl AsRef<Path>, member: &str) -> Result<Vec<u8>, String> {
    Zip::open(zip)?.read(member)
}

/// A file, or `<zip>::<member>`.
pub fn read_source(spec: &str) -> Result<Vec<u8>, String> {
    if let Some(i) = spec.find("::") {
        if i > 0 {
            return read_member(&spec[..i], &spec[i + 2..]);
        }
    }
    std::fs::read(spec).map_err(|e| format!("{spec}: {e}"))
}

/// Bytes of zip members read so far (as stored), for the timing report.
pub static READ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
