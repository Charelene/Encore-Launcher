//! encore-notice: THIRD-PARTY-NOTICES.txt for what Encore ships: every crate the release exes (encore-launcher, encore-stub) are built
//! from, for every target Encore ships for, with its license and the license files of its package as published.
//!
//!   encore-notice <out.txt> [--target <triple>]...   (default: x86_64-pc-windows-gnu and x86_64-unknown-linux-gnu)
//!
//! The crates come from `cargo metadata --locked` (normal dependencies only: build scripts, proc macros' own needs at build time and
//! dev-dependencies are not in the exes, but proc macros themselves are listed as they are in the graph). A crate that declares neither
//! `license` nor `license-file` stops the tool: Encore does not ship what it cannot credit. The Signer's credits gate (encore-signer,
//! `scrutineer credits`) checks the file against the lockfile on its own.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::Value;

/// The exes Encore ships.
const SHIPPED: &[&str] = &["encore-launcher", "encore-stub"];
const TARGETS: &[&str] = &["x86_64-pc-windows-gnu", "x86_64-unknown-linux-gnu"];
/// The file names that hold a package's license, by their start (upper case).
const LICENSE_FILES: &[&str] = &["LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE", "COPYRIGHT"];

struct Crate {
    name: String,
    version: String,
    license: String,
    source: String,
    files: Vec<PathBuf>,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(out) = args.first().filter(|a| !a.starts_with("--")) else {
        eprintln!("usage: encore-notice <out.txt> [--target <triple>]...");
        return ExitCode::from(2);
    };
    let targets: Vec<String> = args.windows(2).filter(|w| w[0] == "--target").map(|w| w[1].clone()).collect();
    let targets: Vec<&str> = if targets.is_empty() {
        TARGETS.to_vec()
    } else {
        targets.iter().map(String::as_str).collect()
    };
    match run(Path::new(out), &targets) {
        Ok(n) => {
            println!("{n} crates in {out}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn run(out: &Path, targets: &[&str]) -> Result<usize, String> {
    let mut crates: BTreeMap<(String, String), Crate> = BTreeMap::new();
    for t in targets {
        let meta = metadata(t)?;
        for c in shipped(&meta)? {
            crates.entry((c.name.clone(), c.version.clone())).or_insert(c);
        }
    }
    let mut text = String::from(
        "Third-party software in Encore\n\nEncore's own code is GPL-3.0-only (LICENSE.txt). It is built from the crates below, each under its own \
         license as published with it.\n",
    );
    for c in crates.values() {
        text.push_str(&format!(
            "\n{}\n{} {}\nLicense: {}\nSource: {}\n",
            "=".repeat(80),
            c.name,
            c.version,
            c.license,
            c.source
        ));
        if c.files.is_empty() {
            text.push_str("\nThe package has no license file; the license above applies as its SPDX identifier publishes it.\n");
        }
        for f in &c.files {
            let body = std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?;
            let name = f.file_name().unwrap_or_default().to_string_lossy();
            text.push_str(&format!("\n--- {name} ---\n{}\n", body.trim_end()));
        }
    }
    std::fs::write(out, text).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(crates.len())
}

fn metadata(target: &str) -> Result<Value, String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let o = std::process::Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--locked", "--filter-platform", target])
        .output()
        .map_err(|e| format!("cargo metadata: {e}"))?;
    if !o.status.success() {
        return Err(format!(
            "cargo metadata --filter-platform {target}: {}",
            String::from_utf8_lossy(&o.stderr)
        ));
    }
    serde_json::from_slice(&o.stdout).map_err(|e| format!("cargo metadata: {e}"))
}

/// The crates the shipped exes are built from (normal dependencies, followed from the workspace's shipped packages), without the
/// workspace's own.
fn shipped(meta: &Value) -> Result<Vec<Crate>, String> {
    let empty = Vec::new();
    let packages = meta["packages"].as_array().unwrap_or(&empty);
    let by_id: BTreeMap<&str, &Value> = packages.iter().filter_map(|p| Some((p["id"].as_str()?, p))).collect();
    let workspace: BTreeSet<&str> = meta["workspace_members"]
        .as_array()
        .unwrap_or(&empty)
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let nodes: BTreeMap<&str, &Value> = meta["resolve"]["nodes"]
        .as_array()
        .unwrap_or(&empty)
        .iter()
        .filter_map(|n| Some((n["id"].as_str()?, n)))
        .collect();
    let mut todo: Vec<&str> = packages
        .iter()
        .filter(|p| SHIPPED.contains(&p["name"].as_str().unwrap_or("")) && workspace.contains(p["id"].as_str().unwrap_or("")))
        .filter_map(|p| p["id"].as_str())
        .collect();
    if todo.len() != SHIPPED.len() {
        return Err(format!("the workspace does not have all of {SHIPPED:?}"));
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    while let Some(id) = todo.pop() {
        if !seen.insert(id) {
            continue;
        }
        for d in nodes.get(id).and_then(|n| n["deps"].as_array()).unwrap_or(&empty) {
            let normal = d["dep_kinds"].as_array().is_some_and(|k| k.iter().any(|k| k["kind"].is_null()));
            if normal && let Some(pkg) = d["pkg"].as_str() {
                todo.push(pkg);
            }
        }
    }
    let mut out = Vec::new();
    for id in seen.into_iter().filter(|id| !workspace.contains(id)) {
        let p = by_id.get(id).ok_or_else(|| format!("no package {id}"))?;
        let name = p["name"].as_str().unwrap_or("").to_string();
        let version = p["version"].as_str().unwrap_or("").to_string();
        let dir = Path::new(p["manifest_path"].as_str().unwrap_or(""))
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .map_err(|e| format!("{name} {version}: {}: {e}", dir.display()))?
            .flatten()
            .filter(|e| e.path().is_file())
            .filter(|e| {
                let n = e.file_name().to_string_lossy().to_uppercase();
                LICENSE_FILES.iter().any(|l| n.starts_with(l))
            })
            .map(|e| e.path())
            .collect();
        if let Some(lf) = p["license_file"].as_str() {
            let lf = dir.join(lf);
            if !files.contains(&lf) {
                files.push(lf);
            }
        }
        files.sort();
        let license = match (p["license"].as_str(), p["license_file"].as_str()) {
            (Some(l), _) => l.to_string(),
            (None, Some(f)) => format!("see {f}"),
            (None, None) => return Err(format!("{name} {version} declares no license: Encore cannot ship it")),
        };
        let source = p["repository"]
            .as_str()
            .map_or_else(|| format!("https://crates.io/crates/{name}"), str::to_string);
        out.push(Crate {
            name,
            version,
            license,
            source,
            files,
        });
    }
    Ok(out)
}
