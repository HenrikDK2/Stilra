//! Workspace facts from `cargo metadata`.

use super::json::Json;
use super::{Result, process};
use std::path::{Path, PathBuf};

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

pub fn metadata() -> Result<Json> {
    let bytes = process::stdout(
        "cargo",
        &["metadata", "--format-version", "1", "--no-deps", "--locked"],
    )?;
    let text = String::from_utf8(bytes).map_err(|error| error.to_string())?;

    Json::parse(&text)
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
