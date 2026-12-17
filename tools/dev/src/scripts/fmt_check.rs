//! `fmt-check`: `cargo fmt --all -- --check` with a content-hash cache. Only Rust files whose
//! bytes (or the rustfmt version or config) changed since the last passing check run through
//! rustfmt. Same verdict as the full check on any tree; the cache only records files that passed.

use crate::common::sha256::Sha256;
use crate::common::{Result, finish, process};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};

fn tracked_rust_files() -> Result<Vec<String>> {
    let out = process::stdout(
        "git",
        &["ls-files", "-z", "-co", "--exclude-standard", "--", "*.rs"],
    )?;
    let mut files: Vec<String> = out
        .split(|&b| b == 0)
        .filter(|name| !name.is_empty())
        .map(|name| String::from_utf8_lossy(name).into_owned())
        .filter(|name| std::path::Path::new(name).is_file())
        .collect();
    files.sort();

    Ok(files)
}

fn hash_files(files: &[String]) -> Result<Vec<String>> {
    let mut child = Command::new("git")
        .args(["hash-object", "--stdin-paths"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("git: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("git: no stdin")?;
    let input = format!("{}\n", files.join("\n"));
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    let _ = writer.join();

    if !output.status.success() {
        return Err("git hash-object failed".into());
    }

    Ok(String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .map(str::to_string)
        .collect())
}

/// Path and stamp of the first `rustfmt` on PATH.
fn rustfmt_identity() -> Option<String> {
    let path = std::env::var_os("PATH")?;
    let found = std::env::split_paths(&path)
        .map(|dir| dir.join("rustfmt"))
        .find(|candidate| candidate.is_file())?;
    let real = found.canonicalize().unwrap_or(found);

    stamp(&real.display().to_string())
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

/// `path mtime-ns size` of a file: equal stamps mean the file passed before unchanged.
fn stamp(name: &str) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(name).ok()?;

    Some(format!(
        "{name}\t{}.{}\t{}",
        meta.mtime(),
        meta.mtime_nsec(),
        meta.len()
    ))
}

fn write_atomic(path: &std::path::Path, body: &str) -> Result<()> {
    let temporary = path.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&temporary, body).map_err(|e| e.to_string())?;
    std::fs::rename(&temporary, path).map_err(|e| e.to_string())
}

pub fn check() -> Result<()> {
    let files = tracked_rust_files()?;
    let cache = cache_path()?;
    let stamps_path = cache.with_extension("stamps");
    let known_stamps: BTreeSet<String> = std::fs::read_to_string(&stamps_path)
        .map(|text| text.lines().map(str::to_string).collect())
        .unwrap_or_default();
    let stamps: Vec<Option<String>> = files.iter().map(|name| stamp(name)).collect();
    // Warm path: every stamp passed before, no hashing and no process.
    let unknown: Vec<usize> = (0..files.len())
        .filter(|&i| stamps[i].as_ref().is_none_or(|s| !known_stamps.contains(s)))
        .collect();

    if unknown.is_empty() {
        return Ok(());
    }

    let known: BTreeSet<String> = std::fs::read_to_string(&cache)
        .map(|text| text.split_whitespace().map(str::to_string).collect())
        .unwrap_or_default();
    let names: Vec<String> = unknown.iter().map(|&i| files[i].clone()).collect();
    let hashes = hash_files(&names)?;
    let pending: Vec<(&String, &String)> = names
        .iter()
        .zip(&hashes)
        .filter(|(_, hash)| !known.contains(*hash))
        .collect();

    if !pending.is_empty() {
        run_rustfmt(&pending)?;
    }

    let mut keep: BTreeSet<String> = known;
    keep.extend(hashes.iter().cloned());
    let body: Vec<&str> = keep.iter().map(String::as_str).collect();
    write_atomic(&cache, &format!("{}\n", body.join("\n")))?;
    let live: BTreeSet<String> = stamps.into_iter().flatten().collect();
    let body: Vec<&str> = live.iter().map(String::as_str).collect();

    write_atomic(&stamps_path, &format!("{}\n", body.join("\n")))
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
