//! Where a registry mod's files go in Forza Horizon 2's Azimuth folder (the registry gives no layout; fh2mods.com 2026-11-15):
//!   a `fh2-mods/` folder in the zip (at any depth up to 3)   -> the Azimuth folder's fh2-mods, as FH2 Mod Platform mods are shipped
//!   folders with a `mod.json` (Extra Options packages)       -> mods/Forza Horizon 2/<folder>
//! Loaders next to azimuth.exe (DWrite.dll, d3dcompiler_47.dll, winmm.dll) are never taken from a mod: the launcher keeps its pinned ones.
//! Anything else is not a layout this launcher knows: the mod's page is opened instead.

use std::collections::BTreeMap;

use encore_core::mods::Layout;

use crate::extra::EXTRA_MODS_DIR;
use crate::pins;
use crate::shim::MODS_DIR;

/// The registry's game id for Forza Horizon 2.
pub const REGISTRY_GAME: &str = "forza-horizon-2-pc";
pub const REGISTRY_URL: &str = "https://fh2mods.com/api/registry/v1";
/// Loaders the pinned platform and Extra Options own.
const LOADERS: [&str; 3] = ["dwrite.dll", "d3dcompiler_47.dll", "winmm.dll"];

/// The registry slugs the launcher keeps at its own pins (online play depends on them), its own shim, and Azimuth (Encore installs its
/// pinned build, encore_core::azimuth_install).
pub fn locked(slug: &str) -> bool {
    slug == "fh2mp" || slug == "azimuth" || pins::ALL.iter().any(|p| p.registry == slug)
}

/// The registry slugs this game always has once set up (for dependency checks).
pub fn always_present() -> Vec<String> {
    let mut v: Vec<String> = [
        "azimuth",
        "fh2-pc",
        "forza-horizon-2",
        "mod-platform",
        "fh2-mod-platform",
        "extra-options",
        "fh2mp",
    ]
    .map(String::from)
    .to_vec();
    v.extend(pins::ALL.iter().map(|p| p.registry.to_string()));
    v.sort();
    v.dedup();
    v
}

pub struct Fh2Layout;

impl Layout for Fh2Layout {
    fn place(&self, files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<(String, Vec<u8>)>, String> {
        let mut out = Vec::new();
        // FH2 Mod Platform mods: everything under the first fh2-mods/ folder found
        let prefix = files.keys().filter_map(|k| {
            let parts: Vec<&str> = k.split('/').collect();
            let i = parts.iter().take(4).position(|p| p.eq_ignore_ascii_case(MODS_DIR))?;
            Some(parts[..=i].join("/") + "/")
        });
        if let Some(prefix) = prefix.min_by_key(|p| p.len()) {
            for (k, v) in files {
                if let Some(rest) = k.strip_prefix(&prefix)
                    && !rest.is_empty()
                {
                    out.push((format!("{MODS_DIR}/{rest}"), v.clone()));
                }
            }
        }
        // Extra Options packages: each folder holding a mod.json
        let packages: Vec<String> = files
            .keys()
            .filter(|k| {
                k.rsplit('/').next().is_some_and(|n| n.eq_ignore_ascii_case("mod.json")) && !k.to_lowercase().contains(&format!("{MODS_DIR}/"))
            })
            .filter_map(|k| k.rsplit_once('/').map(|(dir, _)| dir.to_string()))
            .collect();
        for dir in &packages {
            let name = dir.rsplit('/').next().unwrap_or(dir);
            for (k, v) in files {
                if let Some(rest) = k.strip_prefix(&format!("{dir}/")) {
                    out.push((format!("{EXTRA_MODS_DIR}/{name}/{rest}"), v.clone()));
                }
            }
        }
        out.retain(|(rel, _)| !LOADERS.contains(&rel.rsplit('/').next().unwrap_or("").to_lowercase().as_str()));
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out.dedup_by(|a, b| a.0 == b.0);
        if out.is_empty() {
            return Err("this mod is not laid out as an FH2 Mod Platform mod or an Extra Options package: open its page to install it".into());
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(names: &[&str]) -> BTreeMap<String, Vec<u8>> {
        names.iter().map(|n| (n.to_string(), n.as_bytes().to_vec())).collect()
    }

    fn rels(v: Vec<(String, Vec<u8>)>) -> Vec<String> {
        v.into_iter().map(|(r, _)| r).collect()
    }

    #[test]
    fn platform_mods_and_extra_options_packages() {
        // HonkHonk's own zip: HonkHonk_v0.4.0/fh2-mods/...
        let honk = files(&[
            "HonkHonk_v0.4.0/fh2-mods/HonkHonk.dll",
            "HonkHonk_v0.4.0/fh2-mods/HonkHonk/x.bank",
            "HonkHonk_v0.4.0/README.md",
        ]);
        assert_eq!(
            rels(Fh2Layout.place(&honk).unwrap()),
            vec!["fh2-mods/HonkHonk.dll", "fh2-mods/HonkHonk/x.bank"]
        );
        // a mod that brings its own platform loader: the loader is left out
        let nitro = files(&["azimuth-windows/DWrite.dll", "azimuth-windows/fh2-mods/FnFNitro.dll"]);
        assert_eq!(rels(Fh2Layout.place(&nitro).unwrap()), vec!["fh2-mods/FnFNitro.dll"]);
        // a car pack as Extra Options packages
        let pack = files(&["Cars/RX7 Pack/mod.json", "Cars/RX7 Pack/media/cars/x.carbin", "Install.txt"]);
        assert_eq!(
            rels(Fh2Layout.place(&pack).unwrap()),
            vec![
                "mods/Forza Horizon 2/RX7 Pack/media/cars/x.carbin",
                "mods/Forza Horizon 2/RX7 Pack/mod.json"
            ]
        );
        assert!(Fh2Layout.place(&files(&["Tool.exe", "readme.txt"])).is_err());
    }

    #[test]
    fn the_launchers_own_mods_are_locked() {
        for s in [
            "fh2mp",
            "honkhonk",
            "extra-options",
            "fh2-anna",
            "fh2-nitrosystem",
            "fh2underglow",
            "achievements",
            "azimuth",
        ] {
            assert!(locked(s), "{s}");
        }
        assert!(!locked("azimuth-rpc") && !locked("fh2-drift-parts"));
        assert!(always_present().contains(&"extra-options".to_string()));
    }
}
