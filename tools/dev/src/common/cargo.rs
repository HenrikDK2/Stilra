//! Workspace facts from `cargo metadata`.

use super::json::Json;
use super::{Result, process};
use std::path::{Path, PathBuf};

pub struct Dependency {
    pub name: String,
    /// `normal`, `dev` or `build`.
    pub kind: String,
}

pub struct Package {
    pub name: String,
    pub manifest: PathBuf,
    pub dependencies: Vec<Dependency>,
}

impl Package {
    pub fn directory(&self) -> &Path {
        self.manifest.parent().unwrap_or(Path::new("."))
    }
}

/// Workspace members and their direct dependencies (`--no-deps --locked`).
pub fn packages() -> Result<Vec<Package>> {
    let bytes = process::stdout(
        "cargo",
        &["metadata", "--format-version", "1", "--no-deps", "--locked"],
    )?;
    let text = String::from_utf8(bytes).map_err(|error| error.to_string())?;

    parse_packages(&Json::parse(&text)?)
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
                name: dep.get("name").as_str().unwrap_or("").to_string(),
                kind: dep.get("kind").as_str().unwrap_or("normal").to_string(),
            })
            .collect();
        packages.push(Package {
            name: name.to_string(),
            manifest: PathBuf::from(manifest),
            dependencies,
        });
    }

    Ok(packages)
}
