//! The flake's dev shell, evaluated once per `flake.lock` instead of by every `nix develop`.
//!
//! `nix print-dev-env` writes the shell as a bash script; later runs `source` it, which skips the
//! flake evaluation. Any failure falls back to `nix develop`.

use super::cache;
use crate::common::sha256::Sha256;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn hash_inputs(path: &Path, digest: &mut Sha256) -> std::io::Result<()> {
    digest.update(path.file_name().unwrap_or_default().as_encoded_bytes());
    digest.update(&[0]);
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() {
        let mut children = fs::read_dir(path)?.collect::<std::io::Result<Vec<_>>>()?;
        children.sort_by_key(fs::DirEntry::file_name);
        for child in children {
            hash_inputs(&child.path(), digest)?;
        }
    } else {
        digest.update(&fs::read(path)?);
    }

    digest.update(&[0]);
    Ok(())
}

fn key(worktree: &Path) -> Option<String> {
    let mut digest = Sha256::default();
    for name in ["flake.lock", "flake.nix"] {
        hash_inputs(&worktree.join(name), &mut digest).ok()?;
    }

    for name in ["nix", "rust-toolchain", "rust-toolchain.toml"] {
        match hash_inputs(&worktree.join(name), &mut digest) {
            Ok(()) => {}
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound
                    && !worktree.join(name).exists() => {}
            Err(_) => return None,
        }
    }
    digest.update(std::env::consts::ARCH.as_bytes());
    Some(digest.hex()[..32].into())
}

fn available(script: &Path, profile: &Path) -> bool {
    fs::metadata(script).is_ok_and(|meta| meta.is_file() && meta.len() != 0) && profile.exists()
}

/// A bash script that enters the dev shell, generated on first use; `None` means use `nix develop`.
pub(super) fn script(root: &Path, worktree: &Path) -> Option<PathBuf> {
    if cache::disabled() {
        return None;
    }
    let directory = cache::base(root)?.join("devenv");
    let path = directory.join(format!("{}.sh", key(worktree)?));
    let profile = path.with_extension("profile");
    if available(&path, &profile) {
        return Some(path);
    }

    let _lease = crate::lane::Lease::attempt(&path.with_extension("lock")).ok()??;
    if available(&path, &profile) {
        return Some(path);
    }
    let partial = path.with_extension(format!("{}.part", std::process::id()));
    let output = Command::new("nix")
        .current_dir(worktree)
        .args(["print-dev-env", ".", "--no-update-lock-file", "--profile"])
        .arg(&profile)
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .ok()
        .filter(|o| o.status.success() && !o.stdout.is_empty())?;
    if !profile.exists() {
        return None;
    }

    let written = fs::write(&partial, output.stdout).and_then(|()| fs::rename(&partial, &path));
    if written.is_err() {
        let _ = fs::remove_file(&partial);
        return None;
    }
    println!("stress: cached dev environment {}", path.display());
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_toolchain_inputs_and_missing_gc_roots_invalidate_the_shell() {
        let root = crate::fixture_io::Scratch::new("devenv-toolchain").unwrap();
        let dir = root.path();
        fs::create_dir(dir.join("nix")).unwrap();
        for path in ["flake.lock", "flake.nix", "nix/rust-toolchain.toml"] {
            fs::write(dir.join(path), "original").unwrap();
        }

        let first = key(dir).unwrap();
        fs::write(dir.join("nix/rust-toolchain.toml"), "next compiler").unwrap();
        assert_ne!(key(dir).as_deref(), Some(first.as_str()));
        let cached = dir.join("shell.sh");
        let profile = dir.join("shell.profile");
        fs::write(&cached, "environment").unwrap();
        assert!(!available(&cached, &profile));
        fs::write(&profile, "valid generation").unwrap();
        assert!(available(&cached, &profile));
    }
}
