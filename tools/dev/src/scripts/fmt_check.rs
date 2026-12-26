//! `fmt-check`: `cargo fmt --all -- --check` with a content-hash cache. Only Rust files whose
//! bytes (or the rustfmt version or config) changed since the last passing check run through
//! rustfmt. Same verdict as the full check on any tree; the cache only records files that passed.

use crate::common::sha256::Sha256;
use crate::common::{Result, finish, git, process, repo};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

fn tracked_rust_files() -> Result<Vec<String>> {
    let mut files = Vec::new();
    for file in git::working_files(&[])? {
        if !file.ends_with(".rs") {
            continue;
        }

        match std::fs::metadata(repo::root().join(&file)) {
            Ok(info) if info.is_file() => files.push(file),
            Ok(_) => return Err(format!("{file}: expected a regular Rust source")),
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound
                    && !repo::root().join(&file).is_symlink() => {}
            Err(error) => return Err(format!("{file}: {error}")),
        }
    }
    Ok(files)
}

/// Path and stamp of the first `rustfmt` on PATH.
fn rustfmt_identity() -> Option<String> {
    let found = crate::common::process::which("rustfmt")?;
    let real = found.canonicalize().ok()?;
    let hash = crate::common::sha256::sha256(&std::fs::read(&real).ok()?);
    Some(format!("{}:{hash}", real.display()))
}

/// Cache key: the rustfmt identity and config. The rustup shim costs ~50 ms to run, so its stamp,
/// the pinned toolchain and `RUSTUP_TOOLCHAIN` stand for the version; it is asked only without them.
fn cache_path() -> Result<PathBuf> {
    let toolchain = std::env::var("RUSTUP_TOOLCHAIN").unwrap_or_default();
    let pinned = std::fs::read("nix/rust-toolchain.toml").unwrap_or_default();
    let version = match rustfmt_identity() {
        Some(identity) => [identity.as_bytes(), toolchain.as_bytes(), &pinned].join(&b'\0'),
        None => process::stdout("rustfmt", &["--version"])?,
    };
    let mut hash = Sha256::default();
    hash.update(&version);
    hash.update(b"\0");

    for name in [".rustfmt.toml", "rustfmt.toml"] {
        if let Ok(bytes) = std::fs::read(name) {
            hash.update(&bytes);
        }
    }

    hash.update(b"\0edition2024");
    let target = std::env::var("CARGO_TARGET_DIR").unwrap_or_else(|_| ".target".into());

    Ok(PathBuf::from(target).join(format!("fmt-ok-{}", &hash.hex()[..16])))
}

pub fn check() -> Result<()> {
    let root = repo::root();
    let files = tracked_rust_files()?;
    if files.is_empty() {
        return Ok(());
    }

    let cache = cache_path()?;
    let known: BTreeSet<String> = std::fs::read_to_string(&cache)
        .map(|text| text.split_whitespace().map(str::to_string).collect())
        .unwrap_or_default();
    let hashes = git::blob_ids(root, &files)?;
    let pending: Vec<_> = files
        .iter()
        .zip(&hashes)
        .filter(|(_, hash)| !known.contains(*hash))
        .collect();
    if pending.is_empty() {
        return Ok(());
    }

    run_rustfmt(&pending)?;

    let checked: Vec<_> = pending.iter().map(|(name, _)| (*name).clone()).collect();
    let confirmed = git::blob_ids(root, &checked)?;
    if pending
        .iter()
        .zip(confirmed)
        .any(|((_, expected), actual)| **expected != actual)
    {
        return Err("Rust sources changed during formatting check; retry".into());
    }

    let keep: BTreeSet<_> = known.into_iter().chain(hashes).collect();
    let body = keep
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    if let Some(parent) = cache.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("{}: {error}", parent.display()))?;
    }

    crate::common::persist::write(&cache, format!("{body}\n").as_bytes())
        .map_err(|error| format!("{}: {error}", cache.display()))
}

fn run_rustfmt(pending: &[(&String, &String)]) -> Result<()> {
    let names: Vec<&String> = pending.iter().map(|(name, _)| *name).collect();
    let mut children = Vec::new();

    for lane in 0..4 {
        let chunk: Vec<&&String> = names.iter().skip(lane).step_by(4).collect();

        if chunk.is_empty() {
            continue;
        }

        let child = Command::new("rustfmt")
            .args(["--check", "--edition", "2024"])
            .args(chunk.iter().map(|name| name.as_str()))
            .spawn()
            .map_err(|e| format!("rustfmt: {e}"))?;
        children.push(child);
    }

    let mut failed = false;

    for mut child in children {
        failed |= !child.wait().map_err(|e| e.to_string())?.success();
    }

    if failed {
        return Err(String::new());
    }

    Ok(())
}

pub fn run(_args: &[String]) -> ExitCode {
    match check() {
        Err(message) if message.is_empty() => ExitCode::FAILURE,
        other => finish(other),
    }
}
