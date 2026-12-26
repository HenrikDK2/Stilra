//! Repository root: the nearest ancestor of the working directory holding `.git`.

use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

const ROOT_FILES: &[&str] = &[
    ".envrc",
    ".gitignore",
    ".justfile",
    "Cargo.lock",
    "Cargo.toml",
    "LICENSE.md",
    "README.md",
    "flake.lock",
    "flake.nix",
];
const AGENT_ENTRY_POINTS: &[&str] = &[
    "AGENTS.md",
    "CLAUDE.md",
    ".agents/hooks.json",
    ".agents/skills/grill-me",
    ".claude/agents/reviewer.md",
    ".claude/agents/runner.md",
    ".claude/agents/scout.md",
    ".claude/settings.json",
    ".agent-harness",
    ".gitmodules",
    "bin/agent",
    "t3.json",
];
/// Configuration that a tool finds only at a fixed path (cargo-nextest).
const TOOL_ENTRY_POINTS: &[&str] = &[".config/nextest.toml"];
const ROOT_DIRS: &[&str] = &[
    ".cargo",
    ".github",
    ".opencode",
    "docs",
    "libs",
    "nix",
    "packages",
    "tools",
];

/// Keep tracked files under their owning directory, except tool-discovered root entry points.
pub fn layout_problem(name: &str) -> Option<String> {
    let allowed = AGENT_ENTRY_POINTS.contains(&name)
        || TOOL_ENTRY_POINTS.contains(&name)
        || match name.split_once('/') {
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
    use super::layout_problem;

    #[test]
    fn root_entry_points_and_owned_files_are_allowed() {
        for name in [
            "README.md",
            "AGENTS.md",
            ".gitmodules",
            ".agent-harness",
            ".agents/hooks.json",
            ".agents/skills/grill-me",
            "CLAUDE.md",
            ".claude/agents/reviewer.md",
            ".claude/agents/runner.md",
            ".claude/agents/scout.md",
            ".claude/settings.json",
            ".opencode/opencode.jsonc",
            "bin/agent",
            "Cargo.toml",
            "flake.nix",
            "t3.json",
            "docs/README.md",
            ".cargo/clippy.toml",
            "nix/tests/ruff.toml",
            "tools/bench/src/main.rs",
            "packages/stilra-wm/main/Cargo.toml",
            "libs/toolkit/ui/Cargo.toml",
            "tools/scripts/dev/dev",
        ] {
            assert!(layout_problem(name).is_none(), "{name}");
        }
    }

    #[test]
    fn loose_files_and_unowned_directories_are_rejected() {
        for name in [
            "bin/local-tool",
            "notes.md",
            "migration.md",
            "bench/dependency-bench/Cargo.toml",
            ".clippy.toml",
            ".ruff.toml",
            "docs-backup/note.md",
            "docs",
            ".codex/notes.md",
            ".claude/history.json",
            ".claude/CLAUDE.md",
            ".claude/agents/extra.md",
            ".agents/history.json",
            ".agent-harness/docs/README.md",
            ".gitmodules/extra",
        ] {
            assert!(layout_problem(name).is_some(), "{name}");
        }
    }
}
