//! The flake's dev shell, evaluated once per `flake.lock` instead of by every `nix develop`.
//!
//! `nix print-dev-env` writes the shell as a bash script; later runs `source` it, which skips the
//! flake evaluation. Any failure falls back to `nix develop`.

use super::cache;
use crate::common::sha256::Sha256;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn key(worktree: &Path) -> Option<String> {
    let mut digest = Sha256::default();
    for name in ["flake.lock", "flake.nix"] {
        digest.update(&fs::read(worktree.join(name)).ok()?);
        digest.update(&[0]);
    }
    digest.update(std::env::consts::ARCH.as_bytes());
    Some(digest.hex()[..32].into())
}

/// A bash script that enters the dev shell, generated on first use; `None` means use `nix develop`.
pub(super) fn script(root: &Path, worktree: &Path) -> Option<PathBuf> {
    if cache::disabled() {
        return None;
    }
    let directory = cache::base(root)?.join("devenv");
    let path = directory.join(format!("{}.sh", key(worktree)?));
    if path.is_file() {
        return Some(path);
    }
    fs::create_dir_all(&directory).ok()?;
    let partial = path.with_extension(format!("{}.part", std::process::id()));
    let output = Command::new("nix")
        .current_dir(worktree)
        .args(["print-dev-env", ".", "--no-update-lock-file"])
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .ok()
        .filter(|o| o.status.success() && !o.stdout.is_empty())?;
    let written = fs::write(&partial, output.stdout).and_then(|()| fs::rename(&partial, &path));
    if written.is_err() {
        let _ = fs::remove_file(&partial);
        return None;
    }
    println!("stress: cached dev environment {}", path.display());
    Some(path)
}
