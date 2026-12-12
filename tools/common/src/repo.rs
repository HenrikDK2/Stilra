//! Repository root: the nearest ancestor of the working directory holding `.git`.

use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

pub const HANDOFF: &str = "docs/workflow/handoff.md";

const ROOT_FILES: &[&str] = &[
    ".envrc",
    ".gitignore",
    ".justfile",
    "AGENTS.md",
    "Cargo.lock",
    "Cargo.toml",
    "LICENSE.md",
    "README.md",
    "flake.lock",
    "flake.nix",
];
const ROOT_DIRS: &[&str] = &[
    ".cargo", ".claude", ".codex", ".github", "docs", "libs", "nix", "packages", "scripts", "tools",
];

/// Keep tracked files under their owning directory, except tool-discovered root entry points.
pub fn layout_problem(name: &str) -> Option<String> {
    let allowed = match name.split_once('/') {
        Some((directory, _)) => ROOT_DIRS.contains(&directory),
        None => ROOT_FILES.contains(&name),
    };

    (!allowed).then(|| {
        format!(
            "{name}: outside the repository layout; use an owning directory (docs, tools, etc.)"
        )
    })
}

pub fn root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();

    ROOT.get_or_init(|| {
        let start = std::env::current_dir().unwrap_or_default();
        let found = start.ancestors().find(|dir| dir.join(".git").exists());

        found
            .unwrap_or(&start)
            .canonicalize()
            .unwrap_or_else(|_| start.clone())
    })
}

/// `path` relative to the root, if it lies inside.
pub fn relative(path: &Path) -> Option<&Path> {
    path.strip_prefix(root()).ok()
}

/// Remove `.` and `..` components without touching the filesystem.
pub fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();

    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }

    out
}

/// Like Python's `Path.resolve()`: follow symlinks when the path exists, else normalize.
pub fn resolve(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| normalize(path))
}

#[cfg(test)]
mod tests {
    use super::{HANDOFF, layout_problem};

    #[test]
    fn root_entry_points_and_owned_files_are_allowed() {
        for name in [
            "README.md",
            "Cargo.toml",
            "flake.nix",
            HANDOFF,
            ".cargo/clippy.toml",
            "nix/tests/ruff.toml",
            "tools/bench/src/main.rs",
            "packages/wm/wm/Cargo.toml",
            "libs/toolkit/ui/Cargo.toml",
            "scripts/dev/dev",
        ] {
            assert!(layout_problem(name).is_none(), "{name}");
        }
    }

    #[test]
    fn loose_files_and_unowned_directories_are_rejected() {
        for name in [
            "HANDOFF.md",
            "migration.md",
            "bench/dependency-bench/Cargo.toml",
            "integration/CLAUDE.md.example",
            ".agents/plan.md",
            ".clippy.toml",
            ".ruff.toml",
            "docs-backup/note.md",
            "docs",
        ] {
            assert!(layout_problem(name).is_some(), "{name}");
        }
    }
}
