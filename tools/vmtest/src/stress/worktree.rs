//! Check the build worktree a stress run left behind, by the mode its manifest records.

use super::command::DEVENV;
use crate::ensure;
use crate::jv::{Field, show};
use std::path::Path;
use std::process::Command;
use stilra_tool_common::Result;
use stilra_tool_common::json::Json;

pub fn cache_base() -> &'static Path {
    Path::new(DEVENV).parent().unwrap_or(Path::new("/"))
}

fn is_entry(name: &str) -> bool {
    name.len() == 32
        && name
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn git(tree: &Path, args: &[&str]) -> Result<String> {
    let done = Command::new("git")
        .arg("-C")
        .arg(tree)
        .args(args)
        .output()
        .map_err(|error| format!("git: {error}"))?;
    ensure!(
        done.status.success(),
        "git {args:?} failed in {}: {}",
        tree.display(),
        String::from_utf8_lossy(&done.stderr)
    );

    Ok(String::from_utf8_lossy(&done.stdout).trim().to_string())
}

/// Cached: kept in the build cache as a clean checkout of `revision`. Uncached: removed.
pub fn verify_worktree(manifest: &Json, revision: &str, base: &Path) -> Result<()> {
    let cached = manifest.at("worktree_cached")?.flag()?;
    let tree = Path::new(manifest.at("worktree")?.text()?);
    let name = |path: &Path| {
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let in_cache = name(tree) == "tree" && tree.parent().and_then(Path::parent) == Some(base);
    ensure!(
        in_cache == cached,
        "worktree {} cached={cached}: {}",
        tree.display(),
        show(manifest)
    );

    if !cached {
        ensure!(
            !tree.exists(),
            "uncached worktree remains: {}",
            tree.display()
        );

        return Ok(());
    }

    let entry = tree.parent().map(name).unwrap_or_default();
    ensure!(is_entry(&entry), "cache entry name: {}", tree.display());
    ensure!(tree.is_dir(), "missing worktree {}", tree.display());
    ensure!(
        git(tree, &["rev-parse", "HEAD"])? == revision,
        "worktree {} is not {revision}",
        tree.display()
    );
    ensure!(
        git(tree, &["status", "--porcelain", "--untracked-files=normal"])?.is_empty(),
        "dirty {}",
        tree.display()
    );

    Ok(())
}
