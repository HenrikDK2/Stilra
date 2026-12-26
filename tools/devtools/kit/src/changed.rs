//! The crates whose files differ from a base revision.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

/// Git's output for the explicit base, preserving NUL-delimited paths.
pub fn git(root: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map_err(|e| format!("cannot run git: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out.stdout)
}

pub fn paths(bytes: &[u8]) -> impl Iterator<Item = &Path> {
    bytes
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| Path::new(OsStr::from_bytes(path)))
}

fn files(root: &Path, base: &str) -> Result<BTreeSet<PathBuf>, String> {
    let fork = git(root, &["merge-base", "--", base, "HEAD"])?;
    let fork = std::str::from_utf8(&fork).map_err(|error| error.to_string())?;
    // Treat renames as delete + add so the old owner is selected too.
    let diff = git(
        root,
        &[
            "diff",
            "--no-renames",
            "--name-only",
            "-z",
            fork.trim(),
            "--",
        ],
    )?;
    let new = git(root, &["ls-files", "-z", "--others", "--exclude-standard"])?;
    Ok(paths(&diff)
        .chain(paths(&new))
        .map(Path::to_owned)
        .collect())
}

/// Cargo resolves workspace membership, path dependencies and implicit test targets.
pub struct Workspace {
    packages: BTreeMap<String, PathBuf>,
    callers: BTreeMap<PathBuf, BTreeSet<String>>,
    pub journeys: BTreeSet<String>,
}

const CARGO_RECORDS: &str = r#"
import json, os, sys
metadata = json.load(sys.stdin)
members = set(metadata["workspace_members"])

def record(*fields):
    for field in fields:
        sys.stdout.buffer.write(os.fsencode(field) + b"\0")

for package in metadata["packages"]:
    if package["id"] not in members:
        continue
    name = package["name"]
    record("package", name, os.path.dirname(package["manifest_path"]))
    for dependency in package["dependencies"]:
        if dependency.get("path"):
            record("dependency", name, dependency["path"])
    if any(d["name"] in ("stilra-journey", "wm-journey") for d in package["dependencies"]):
        for target in package["targets"]:
            test = target["name"]
            if "test" in target["kind"] and (test == "journeys" or test.startswith(("journeys_", "journey_"))):
                record("journey", name, test)
"#;

impl Workspace {
    pub fn read(root: &Path) -> Result<Self, String> {
        let output = Command::new("cargo")
            .args(["metadata", "--no-deps", "--format-version", "1", "--locked"])
            .current_dir(root)
            .output()
            .map_err(|error| format!("cargo metadata: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "cargo metadata: {}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }

        let raw = crate::cargo::json_records(&output.stdout, CARGO_RECORDS)?;
        let mut workspace = Self {
            packages: BTreeMap::new(),
            callers: BTreeMap::new(),
            journeys: BTreeSet::new(),
        };
        let mut fields = raw
            .strip_suffix(&[0])
            .unwrap_or(&raw)
            .split(|byte| *byte == 0);
        if raw.is_empty() {
            return Ok(workspace);
        }

        while let Some(kind) = fields.next() {
            let name = fields
                .next()
                .and_then(|field| std::str::from_utf8(field).ok())
                .ok_or("invalid cargo package record")?;
            let value = fields.next().ok_or("incomplete cargo package record")?;
            match kind {
                b"package" => {
                    workspace
                        .packages
                        .insert(name.to_owned(), PathBuf::from(OsStr::from_bytes(value)));
                }
                b"dependency" => {
                    workspace
                        .callers
                        .entry(PathBuf::from(OsStr::from_bytes(value)))
                        .or_default()
                        .insert(name.to_owned());
                }
                b"journey" => {
                    let test = std::str::from_utf8(value).map_err(|error| error.to_string())?;
                    workspace.journeys.insert(format!("{name}::{test}"));
                }
                _ => return Err("unknown cargo package record".into()),
            }
        }
        Ok(workspace)
    }

    pub fn affected(&self, root: &Path, base: &str) -> Result<BTreeSet<String>, String> {
        let root = root
            .canonicalize()
            .map_err(|error| format!("{}: {error}", root.display()))?;
        let mut selected = BTreeSet::new();
        for path in files(&root, base)? {
            if path.starts_with("tools/devtools") {
                continue;
            }

            if path.starts_with(".cargo")
                || path.starts_with("nix")
                || path.starts_with("tools/scripts")
                || [
                    "Cargo.toml",
                    "Cargo.lock",
                    "rust-toolchain.toml",
                    "flake.nix",
                    "flake.lock",
                ]
                .iter()
                .any(|name| path == Path::new(name))
            {
                return Ok(self.packages.keys().cloned().collect());
            }

            let full = root.join(path);
            let owner = self
                .packages
                .iter()
                .filter(|(_, dir)| full.starts_with(dir))
                .max_by_key(|(_, dir)| dir.components().count());
            if let Some((name, _)) = owner {
                selected.insert(name);
            } else if full
                .extension()
                .is_some_and(|ext| ext == "rs" || ext == "toml")
            {
                return Ok(self.packages.keys().cloned().collect());
            }
        }

        let mut pending = selected.iter().copied().collect::<Vec<_>>();
        while let Some(package) = pending.pop() {
            let callers = self
                .packages
                .get(package)
                .and_then(|directory| self.callers.get(directory));
            for caller in callers.into_iter().flatten() {
                if selected.insert(caller) {
                    pending.push(caller);
                }
            }
        }
        Ok(selected.into_iter().cloned().collect())
    }
}

/// The `name` in a manifest's `[package]` table.
pub fn package_name(manifest: &str) -> Option<String> {
    let mut in_package = false;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            in_package = line == "[package]";
        } else if in_package && let Some(value) = line.strip_prefix("name") {
            let value = value.trim_start().strip_prefix('=')?.trim();
            return Some(value.trim_matches('"').to_string());
        }
    }
    None
}

/// The package owning `file` (repository-relative): the nearest manifest with
/// a `[package]` above it, inside `workspace`. `read` reads a manifest.
pub fn owner(file: &str, workspace: &str, read: impl Fn(&str) -> Option<String>) -> Option<String> {
    let mut dir = Path::new(file).parent()?;
    while dir.starts_with(workspace) && dir != Path::new(workspace) {
        let manifest = dir.join("Cargo.toml");
        if let Some(name) = read(&manifest.to_string_lossy())
            .as_deref()
            .and_then(package_name)
        {
            return Some(name);
        }
        dir = dir.parent()?;
    }
    None
}

/// Default base ref for Stilra: `origin/dev`, else `dev`, else `main`.
pub fn default_base(root: &Path) -> &'static str {
    for candidate in ["origin/dev", "dev"] {
        let ok = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["rev-parse", "--verify", "--quiet", candidate])
            .output()
            .is_ok_and(|out| out.status.success());
        if ok {
            return candidate;
        }
    }
    "main"
}

#[cfg(test)]
mod tests;
