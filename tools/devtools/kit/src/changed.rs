//! The crates whose files differ from a base revision.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

/// Git's output for `args` in `root`, or its error.
fn git(root: &Path, args: &[&str]) -> Result<String, String> {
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
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Files changed since the merge base with `base`, committed or not, and untracked files.
pub fn files(root: &Path, base: &str) -> Result<BTreeSet<String>, String> {
    let fork = git(root, &["merge-base", base, "HEAD"])?;
    let diff = git(root, &["diff", "--name-only", "-z", fork.trim()])?;
    let new = git(root, &["ls-files", "-z", "--others", "--exclude-standard"])?;
    Ok(diff
        .split('\0')
        .chain(new.split('\0'))
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect())
}

/// Every tracked manifest of a package, relative to `root`.
pub fn manifests(root: &Path) -> Result<Vec<String>, String> {
    let list = git(root, &["ls-files", "-z", "--", "*/Cargo.toml"])?;
    Ok(list
        .split('\0')
        .filter(|p| !p.is_empty() && !p.starts_with("tools/devtools/"))
        .map(str::to_string)
        .collect())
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

/// Packages in the root workspace owning any changed file (skipping the standalone `tools/devtools/` workspace).
pub fn crates(root: &Path, base: &str) -> Result<BTreeSet<String>, String> {
    let read = |path: &str| std::fs::read_to_string(root.join(path)).ok();
    Ok(files(root, base)?
        .iter()
        .filter(|file| !file.starts_with("tools/devtools/"))
        .filter_map(|file| owner(file, "", read))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_package_name_only() {
        let manifest = "[workspace]\nname = \"no\"\n[package]\nversion = 1\nname = \"maths\"\n";
        assert_eq!(package_name(manifest), Some("maths".to_string()));
        assert_eq!(package_name("[workspace]\nmembers = []\n"), None);
    }

    #[test]
    fn the_nearest_package_manifest_owns_a_file() {
        let read = |path: &str| match path {
            "packages/stilra-wm/core/Cargo.toml" => {
                Some("[package]\nname = \"wm-core\"".to_string())
            }
            "Cargo.toml" => Some("[workspace]\n".to_string()),
            _ => None,
        };
        assert_eq!(
            owner("packages/stilra-wm/core/src/x/y.rs", "", read),
            Some("wm-core".into())
        );
        assert_eq!(
            owner("packages/stilra-wm/core/Cargo.toml", "", read),
            Some("wm-core".into())
        );
        assert_eq!(owner("notes/x.md", "", read), None);
        assert_eq!(owner("Cargo.lock", "", read), None);
        assert_eq!(owner("tools/devtools/execute", "", read), None);
    }
}
