//! Workspace facts from `cargo metadata`.

use super::json::Json;
use super::{Result, repo};
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Dependency {
    pub name: String,
    /// `normal`, `dev` or `build`.
    pub kind: String,
    /// Version requirement, e.g. `=0.10.1`.
    pub req: String,
    pub uses_default_features: bool,
}

pub struct Target {
    pub name: String,
    pub kinds: Vec<String>,
    pub doctest: bool,
    pub source: PathBuf,
}

pub struct Package {
    pub name: String,
    pub edition: String,
    pub manifest: PathBuf,
    pub dependencies: Vec<Dependency>,
    pub targets: Vec<Target>,
}

impl Package {
    pub fn directory(&self) -> &Path {
        self.manifest.parent().unwrap_or(Path::new("."))
    }

    pub fn has_bin(&self) -> bool {
        self.targets
            .iter()
            .any(|t| t.kinds.iter().any(|k| k == "bin"))
    }
}

/// Workspace members and their direct dependencies (`--no-deps --locked`).
pub fn packages() -> Result<Vec<Package>> {
    parse_packages(&metadata()?)
}

/// Get Cargo's current view, including implicit targets, members and configuration.
pub fn metadata() -> Result<Json> {
    metadata_at(repo::root())
}

fn metadata_at(root: &Path) -> Result<Json> {
    let output = Command::new("cargo")
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--locked",
            "--offline",
        ])
        .current_dir(root)
        .output()
        .map_err(|error| format!("cargo metadata: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo metadata: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Json::parse(std::str::from_utf8(&output.stdout).map_err(|error| error.to_string())?)
}

fn text(json: &Json, key: &str) -> String {
    json.get(key).as_str().unwrap_or("").to_string()
}

pub fn parse_packages(metadata: &Json) -> Result<Vec<Package>> {
    let mut packages = Vec::new();

    for package in metadata.get("packages").items() {
        let name = package.get("name").as_str().ok_or("package without name")?;
        let manifest = package
            .get("manifest_path")
            .as_str()
            .ok_or("package without manifest")?;
        let dependencies = package
            .get("dependencies")
            .items()
            .iter()
            .map(|dep| Dependency {
                name: text(dep, "name"),
                kind: dep.get("kind").as_str().unwrap_or("normal").to_string(),
                req: text(dep, "req"),
                uses_default_features: dep.get("uses_default_features").as_bool().unwrap_or(true),
            })
            .collect();
        let targets = package
            .get("targets")
            .items()
            .iter()
            .map(|target| Target {
                name: text(target, "name"),
                doctest: target.get("doctest").as_bool() == Some(true),
                source: PathBuf::from(text(target, "src_path")),
                kinds: target
                    .get("kind")
                    .items()
                    .iter()
                    .filter_map(|k| k.as_str())
                    .map(String::from)
                    .collect(),
            })
            .collect();
        packages.push(Package {
            name: name.to_string(),
            edition: text(package, "edition"),
            manifest: PathBuf::from(manifest),
            dependencies,
            targets,
        });
    }

    Ok(packages)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn metadata_reflects_new_targets_member_globs_and_target_dir() {
        let repo = TempDir::new("cargo-metadata");
        repo.write(
            "Cargo.toml",
            "[workspace]\nresolver = \"3\"\nmembers = [\"members/*\"]\n",
        );
        repo.write(
            "members/first/Cargo.toml",
            "[package]\nname = \"first\"\nversion = \"0.1.0\"\n",
        );
        repo.write("members/first/src/lib.rs", "");
        let lock = |root: &Path| {
            assert!(
                Command::new("cargo")
                    .args(["generate-lockfile", "--offline"])
                    .current_dir(root)
                    .status()
                    .unwrap()
                    .success()
            );
        };
        lock(repo.path());
        let packages = || parse_packages(&metadata_at(repo.path()).unwrap()).unwrap();
        assert_eq!(packages()[0].targets.len(), 1);
        let test = repo.write("members/first/tests/new_test.rs", "");
        assert_eq!(packages()[0].targets.len(), 2);
        std::fs::remove_file(test).unwrap();
        assert_eq!(packages()[0].targets.len(), 1);

        repo.write(
            "members/second/Cargo.toml",
            "[package]\nname = \"second\"\nversion = \"0.1.0\"\n",
        );
        repo.write("members/second/src/lib.rs", "");
        lock(repo.path());
        assert_eq!(packages().len(), 2);
        repo.write(
            ".cargo/config.toml",
            "[build]\ntarget-dir = \"elsewhere\"\n",
        );
        let target = metadata_at(repo.path()).unwrap();
        if std::env::var_os("CARGO_TARGET_DIR").is_none() {
            assert!(
                target
                    .get("target_directory")
                    .as_str()
                    .unwrap()
                    .ends_with("/elsewhere")
            );
        }
    }
}
