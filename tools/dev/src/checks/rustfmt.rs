//! Rewrite changed Rust files with rustfmt; check the workspace when a global file moved.

use super::scope::{Changes, Directories, is_global, owner};
use crate::common::{Result, process, repo};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

const DEFAULT_EDITION: &str = "2024";
const CHUNK: usize = 100;

fn config_for(path: &Path) -> Option<PathBuf> {
    let root = repo::root();

    for directory in path.ancestors().skip(1) {
        for name in [".rustfmt.toml", "rustfmt.toml"] {
            let candidate = root.join(directory).join(name);

            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

fn format_source(path: &Path, edition: &str, source: &[u8]) -> Result<Vec<u8>> {
    let mut command = Command::new("rustfmt");
    command.args(["--edition", edition]);

    if let Some(config) = config_for(path) {
        command.arg("--config-path").arg(config);
    }

    let mut child = command
        .args(["--emit", "stdout"])
        .current_dir(repo::root())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("rustfmt: {error}"))?;
    let mut stdin = child.stdin.take().ok_or("rustfmt: no stdin")?;
    let input = source.to_vec();
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let output = child
        .wait_with_output()
        .map_err(|error| format!("rustfmt: {error}"))?;
    let _ = writer.join();

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);

        return Err(format!("rustfmt: {}: {}", path.display(), stderr.trim()));
    }

    Ok(output.stdout)
}

type Group = (String, Option<PathBuf>);

/// Files that rustfmt would change, found in batches (one process per chunk, not per file).
fn mismatched(files: &BTreeMap<Group, Vec<PathBuf>>) -> Result<BTreeSet<PathBuf>> {
    let mut jobs: Vec<(&Group, &[PathBuf])> = Vec::new();

    for (group, paths) in files {
        jobs.extend(paths.chunks(CHUNK).map(|chunk| (group, chunk)));
    }

    let found = Mutex::new(BTreeSet::new());
    let failure = Mutex::new(None);
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(1, usize::from);

    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(((edition, config), chunk)) = jobs.get(next.fetch_add(1, SeqCst)) {
                    match list_mismatched(edition, config.as_deref(), chunk) {
                        Ok(names) => found.lock().unwrap().extend(names),
                        Err(message) => *failure.lock().unwrap() = Some(message),
                    }
                }
            });
        }
    });

    match failure.into_inner().unwrap() {
        Some(message) => Err(message),
        None => Ok(found.into_inner().unwrap()),
    }
}

fn list_mismatched(
    edition: &str,
    config: Option<&Path>,
    chunk: &[PathBuf],
) -> Result<Vec<PathBuf>> {
    let mut command = Command::new("rustfmt");
    command.args(["--edition", edition, "--check", "--files-with-diff"]);

    if let Some(config) = config {
        command.arg("--config-path").arg(config);
    }

    let output = command
        .arg("--")
        .args(chunk)
        .current_dir(repo::root())
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("rustfmt: {error}"))?;
    let listed: Vec<PathBuf> = std::str::from_utf8(&output.stdout)
        .map_err(|error| format!("rustfmt: invalid file list: {error}"))?
        .lines()
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
        .collect();

    // A parse error can accompany a nonempty diff list in the same batch.
    if output.status.success()
        || (output.status.code() == Some(1) && output.stderr.is_empty() && !listed.is_empty())
    {
        return Ok(listed);
    }

    Err(format!(
        "rustfmt: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}

/// Format changed `.rs` files in place; returns the rewritten paths.
pub fn run_format(changes: Option<&Changes>, directories: &Directories) -> Result<Vec<PathBuf>> {
    let mut rewritten = Vec::new();
    let mut files: BTreeMap<Group, Vec<PathBuf>> = BTreeMap::new();

    for path in changes.into_iter().flatten() {
        if path.extension().is_none_or(|ext| ext != "rs") || !repo::root().join(path).is_file() {
            continue;
        }

        // rustfmt takes UTF-8 arguments and prints one path per line.
        if repo::root()
            .join(path)
            .to_str()
            .is_none_or(|name| name.contains(['\n', '\r']))
        {
            return Err(format!(
                "rustfmt: expected a UTF-8 path without line breaks: {path:?}"
            ));
        }

        let edition = owner(path, directories).map_or(DEFAULT_EDITION, |m| m.edition.as_str());
        let group = (edition.to_string(), config_for(path));
        files.entry(group).or_default().push(path.clone());
    }

    let differing = mismatched(&files)?;

    for path in changes.into_iter().flatten() {
        let absolute = repo::root().join(path);

        if !differing.contains(path) && !differing.contains(&absolute) {
            continue;
        }

        let edition = owner(path, directories).map_or(DEFAULT_EDITION, |m| m.edition.as_str());
        let source =
            std::fs::read(&absolute).map_err(|error| format!("{}: {error}", path.display()))?;
        let formatted = format_source(path, edition, &source)?;

        if formatted == source {
            continue;
        }

        let linked = std::fs::symlink_metadata(&absolute).is_ok_and(|m| m.is_symlink());

        if linked {
            return Err(format!("rustfmt: {} needs formatting", path.display()));
        }

        std::fs::write(&absolute, formatted)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        println!("rustfmt: formatted {}", path.display());
        rewritten.push(path.clone());
    }

    if changes.is_none_or(|found| found.iter().any(|path| is_global(path))) {
        let ok = process::passes("cargo", &["fmt", "--all", "--", "--check"])?;

        if !ok {
            return Err("cargo fmt --all -- --check failed".to_string());
        }
    }

    Ok(rewritten)
}
