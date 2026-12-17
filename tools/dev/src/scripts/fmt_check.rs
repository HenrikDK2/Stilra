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

fn cache_path() -> Result<PathBuf> {
    let version = process::stdout("rustfmt", &["--version"])?;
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
    let files = tracked_rust_files()?;
    let cache = cache_path()?;
    let known: BTreeSet<String> = std::fs::read_to_string(&cache)
        .map(|text| text.split_whitespace().map(str::to_string).collect())
        .unwrap_or_default();
    let hashes = hash_files(&files)?;
    let pending: Vec<(&String, &String)> = files
        .iter()
        .zip(&hashes)
        .filter(|(_, hash)| !known.contains(*hash))
        .collect();

    if pending.is_empty() {
        return Ok(());
    }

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

    let live: BTreeSet<&String> = hashes.iter().collect();
    let mut keep: BTreeSet<&String> = known.iter().filter(|hash| live.contains(hash)).collect();
    keep.extend(pending.iter().map(|(_, hash)| *hash));
    let body: Vec<&str> = keep.iter().map(|hash| hash.as_str()).collect();
    let temporary = cache.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&temporary, format!("{}\n", body.join("\n"))).map_err(|e| e.to_string())?;
    std::fs::rename(&temporary, &cache).map_err(|e| e.to_string())
}

pub fn run(_args: &[String]) -> ExitCode {
    match check() {
        Err(message) if message.is_empty() => ExitCode::FAILURE,
        other => finish(other),
    }
}
