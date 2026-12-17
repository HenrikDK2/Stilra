//! Owning file of a ledger entry: a repo path, or `external: kernel/driver/client (detail)`.

use std::collections::BTreeSet;
use std::path::Path;

const REPO_ROOTS: [&str; 3] = ["packages/", "libs/", "tools/"];
const WM_PACKAGE: &str = "packages/stilra-wm";

/// The repo's Rust files and `packages/*` crates, to resolve the bare `render/gpu/kms.rs` paths
/// of spans and symbols to the file they name.
#[derive(Default)]
pub struct Repo {
    files: Vec<String>,
    packages: BTreeSet<String>,
}

impl Repo {
    /// Index `root`: `.rs` files under `packages`, `libs` and `tools`, and the `packages/*` dirs.
    pub fn scan(root: &Path) -> Self {
        let mut repo = Self::default();
        for top in ["packages", "libs", "tools"] {
            repo.walk(root, Path::new(top));
        }
        repo.files.sort_unstable();
        repo
    }

    fn walk(&mut self, root: &Path, dir: &Path) {
        let Ok(entries) = std::fs::read_dir(root.join(dir)) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name == "target" {
                continue;
            }
            let rel = dir.join(&name);
            if entry.path().is_dir() {
                self.walk(root, &rel);
            } else if name.ends_with(".rs") {
                self.files.push(rel.to_string_lossy().into_owned());
            }
        }
        let parts: Vec<_> = dir.iter().collect();
        if parts.len() == 2 && parts[0] == "packages" {
            self.packages.insert(dir.to_string_lossy().into_owned());
        }
    }

    /// A synthetic index (tests).
    #[cfg(test)]
    pub fn of(files: &[&str]) -> Self {
        let mut packages = BTreeSet::new();
        for file in files {
            let parts: Vec<&str> = file.split('/').collect();
            if parts.len() > 2 && parts[0] == "packages" {
                packages.insert(parts[..2].join("/"));
            }
        }
        Self {
            files: files.iter().map(|f| (*f).to_owned()).collect(),
            packages,
        }
    }

    /// The repo file a bare relative path ends with. Several candidates resolve to the one under
    /// `prefer` when unique there, else to the package directory they share, never to a guess.
    fn resolve(&self, bare: &str, prefer: Option<&str>) -> Option<String> {
        let bare = bare.trim_start_matches("./").trim_start_matches("src/");
        if bare.is_empty() || !bare.ends_with(".rs") {
            return None;
        }
        let tail = format!("/{bare}");
        let hits: Vec<&String> = self
            .files
            .iter()
            .filter(|f| f.ends_with(&tail) || f.as_str() == bare)
            .collect();
        match hits.as_slice() {
            [] => None,
            [one] => Some((*one).clone()),
            many => {
                let near: Vec<&&String> = many
                    .iter()
                    .filter(|f| prefer.is_some_and(|p| f.starts_with(p)))
                    .collect();
                if let [one] = near.as_slice() {
                    return Some((***one).clone());
                }
                let pool: Vec<&str> = if near.is_empty() {
                    many.iter().map(|f| f.as_str()).collect()
                } else {
                    near.iter().map(|f| f.as_str()).collect()
                };
                let first = package(pool[0]);
                pool.iter().all(|f| package(f) == first).then_some(first)
            }
        }
    }

    /// `packages/<binary>` of a Stilra process: `wm` and `stilra-wm` are `packages/stilra-wm`; a
    /// cut name (`stilra-wallpape`) matches the one package it starts.
    pub fn process_package(&self, process: &str) -> Option<String> {
        let name = stilra_score::binary(process);
        if stilra_score::is_wm(name) {
            return Some(WM_PACKAGE.to_owned());
        }
        let exact = format!("packages/{name}");
        if self.packages.contains(&exact) {
            return Some(exact);
        }
        let mut cut = self
            .packages
            .iter()
            .filter(|p| name.len() >= 8 && p[9..].starts_with(name));
        match (cut.next(), cut.next()) {
            (Some(one), None) => Some(one.clone()),
            _ => None,
        }
    }

    /// Owning file of `detail`, a source path, module or subsystem name of a row of `process`.
    pub fn map(&self, detail: &str, process: &str) -> String {
        let prefer = self.process_package(process);
        let path = detail.split(':').next().unwrap_or(detail);
        for root in REPO_ROOTS {
            if let Some(at) = path.find(root)
                && !path.contains("/.cargo/registry/")
            {
                return path[at..].to_owned();
            }
        }
        if !path.contains("/.cargo/registry/")
            && let Some(file) = self.resolve(path, prefer.as_deref())
        {
            return file;
        }
        // A frame inside the process's own binary (`.stilra-wm-wrapped+0x805107`) is its code.
        match prefer {
            Some(package) if is_own_binary(detail, process) => package,
            _ => external(detail),
        }
    }
}

fn is_own_binary(detail: &str, process: &str) -> bool {
    let module = detail.rsplit_once("+0x").map_or(detail, |(m, _)| m);
    let (module, process) = (stilra_score::binary(module), stilra_score::binary(process));
    module.starts_with("stilra-")
        && (module == process
            || (stilra_score::is_wm(module) && stilra_score::is_wm(process))
            || (process.len() >= 8 && module.starts_with(process)))
}

fn external(detail: &str) -> String {
    let lower = detail.to_ascii_lowercase();
    let class = if lower.contains("kernel") || lower.contains("vmlinux") || lower.starts_with("[k")
    {
        "kernel"
    } else if [
        "vulkan", "mesa", "libgl", "nvidia", "radv", "lvp", "libdrm", "amdgpu", "i915",
    ]
    .iter()
    .any(|word| lower.contains(word))
    {
        "driver"
    } else {
        "client"
    };
    let detail = if detail.is_empty() { "unknown" } else { detail };
    format!("external: {class} ({detail})")
}

/// Package of a repo path: the owning crate directory (`packages/a/b`, `libs/a/b`, `tools/a`).
pub fn package(file: &str) -> String {
    let depth = if file.starts_with("tools/") { 2 } else { 3 };
    let parts: Vec<&str> = file.split('/').collect();
    if file.starts_with("external") || !REPO_ROOTS.iter().any(|r| file.starts_with(r)) {
        return "external".to_owned();
    }
    parts[..depth.min(parts.len())].join("/")
}
