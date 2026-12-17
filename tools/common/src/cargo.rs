//! Workspace facts from `cargo metadata`.

use super::json::Json;
use super::{Result, process, repo};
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

/// `cargo metadata --no-deps`, run once and remembered in `.target/dev-env/cargo-metadata`
/// together with the stamp (mtime, size) of the lock, the root manifest and every member
/// manifest: a new member needs a root manifest edit, so any change moves a stamp.
pub fn metadata() -> Result<Json> {
    let cache = repo::root().join(".target/dev-env/cargo-metadata");

    if let Some(json) = std::fs::read_to_string(&cache)
        .ok()
        .and_then(|text| fresh(&text))
    {
        return Ok(json);
    }

    let bytes = process::stdout(
        "cargo",
        &[
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--locked",
            "--offline",
        ],
    )?;
    let text = String::from_utf8(bytes).map_err(|error| error.to_string())?;
    let json = Json::parse(&text)?;
    let mut inputs = vec!["Cargo.toml".to_string(), "Cargo.lock".to_string()];
    inputs.extend(
        json.get("packages")
            .items()
            .iter()
            .filter_map(|p| p.get("manifest_path").as_str().map(str::to_string)),
    );
    let stamps: Vec<String> = inputs.iter().filter_map(|path| stamp(path)).collect();

    if stamps.len() == inputs.len() {
        let _ = std::fs::create_dir_all(cache.parent().unwrap_or(Path::new(".")));
        let temp = cache.with_extension(format!("tmp{}", std::process::id()));

        if std::fs::write(&temp, format!("{}\n---\n{text}", stamps.join("\n"))).is_ok() {
            let _ = std::fs::rename(&temp, &cache);
        }
    }

    Ok(json)
}

/// `path<TAB>mtime-ns<TAB>size`, the path made absolute against the repository root.
fn stamp(path: &str) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(repo::root().join(path)).ok()?;

    Some(format!(
        "{path}\t{}.{}\t{}",
        meta.mtime(),
        meta.mtime_nsec(),
        meta.len()
    ))
}

/// The cached metadata when every recorded stamp still holds.
fn fresh(text: &str) -> Option<Json> {
    let (head, body) = text.split_once("\n---\n")?;

    head.lines()
        .all(|line| {
            line.split('\t')
                .next()
                .and_then(stamp)
                .is_some_and(|now| now == line)
        })
        .then(|| Json::parse(body).ok())
        .flatten()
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
