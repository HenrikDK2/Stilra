//! File and environment hashing shared by the gate's pass caches (check_gate_cache.py).

use crate::common::sha256::Sha256;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub const RUNTIME_TOOLS: &[&str] = &[
    "bash",
    "bsdtar",
    "cargo",
    "dbus-daemon",
    "dbus-run-session",
    "fc-list",
    "fc-match",
    "foot",
    "git",
    "grim",
    "just",
    "python3",
    "rustc",
    "rustdoc",
    "sh",
    "taskset",
    "weston",
    "wlr-randr",
    "wtype",
    "xdg-desktop-portal",
];
pub const EXTERNAL_FIXTURES: &[&str] = &[
    "DBUS_TEST_SESSION_CONFIG",
    "FONTCONFIG_FILE",
    "FONTCONFIG_PATH",
    "GST_PLUGIN_SYSTEM_PATH_1_0",
    "JOURNEY_FILES_RUNTIME",
    "JOURNEY_FONTS",
    "JOURNEY_LOOK",
    "LD_LIBRARY_PATH",
    "LD_PRELOAD",
    "STILRA_ZIP_BSDTAR",
    "VK_DRIVER_FILES",
    "VK_ICD_FILENAMES",
    "VK_LAYER_PATH",
    "WM_APPS_MESA",
    "XCURSOR_PATH",
    "XDG_CONFIG_DIRS",
    "XDG_DATA_DIRS",
    "XDG_DESKTOP_PORTAL_LIBEXEC",
    "XKB_CONFIG_ROOT",
];

pub type Stamp = (u64, u64, i64, i64, u64);

pub fn stamp(info: &std::fs::Metadata) -> Stamp {
    (
        info.dev(),
        info.ino(),
        info.ctime_nsec_total(),
        info.mtime_nsec_total(),
        info.size(),
    )
}

trait Nanos {
    fn ctime_nsec_total(&self) -> i64;
    fn mtime_nsec_total(&self) -> i64;
}

impl Nanos for std::fs::Metadata {
    fn ctime_nsec_total(&self) -> i64 {
        self.ctime() * 1_000_000_000 + self.ctime_nsec()
    }

    fn mtime_nsec_total(&self) -> i64 {
        self.mtime() * 1_000_000_000 + self.mtime_nsec()
    }
}

/// Environment as the suites see it: volatile variables dropped, nix-shell scratch normalized.
pub fn suite_environment() -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = std::env::vars()
        .filter(|(name, _)| !matches!(name.as_str(), "_" | "SHLVL"))
        .collect();
    let scratch = std::env::var("NIX_BUILD_TOP").unwrap_or_default();
    let is_scratch = scratch
        .strip_prefix("/tmp/nix-shell.")
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_alphanumeric()));

    if is_scratch {
        for (name, value) in &mut env {
            let named = ["NIX_BUILD_TOP", "TEMP", "TEMPDIR", "TMP", "TMPDIR"];

            if named.contains(&name.as_str()) && *value == scratch {
                *value = "/tmp/nix-shell".to_string();
            }
        }
    }

    env.sort_unstable();

    env
}

/// Hash `paths` (sorted, deduplicated) into `digest`; their stamps, or an error text.
pub fn add_files(digest: &mut Sha256, paths: &[PathBuf]) -> Result<Vec<(PathBuf, Stamp)>, String> {
    let mut unique: Vec<&PathBuf> = paths.iter().collect();
    unique.sort_unstable();
    unique.dedup();
    let mut before = Vec::with_capacity(unique.len());

    for path in &unique {
        if !path.is_file() {
            return Err(format!("{} is not a regular file", path.display()));
        }

        before.push(std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?);
    }

    let hashes = content_hashes(&unique)?;
    let mut stamps = Vec::new();

    for ((path, info), hash) in unique.into_iter().zip(before).zip(hashes) {
        digest.update(path.as_os_str().as_encoded_bytes());
        digest.update(&[0]);

        if let Ok(link) = std::fs::read_link(path) {
            digest.update(link.as_os_str().as_encoded_bytes());
            digest.update(&[0]);
        }

        digest.update(format!("{}:{}\0", info.mode(), info.size()).as_bytes());
        digest.update(hash.as_bytes());
        let after = std::fs::metadata(path).map_err(|e| e.to_string())?;

        if stamp(&after) != stamp(&info) {
            return Err(format!("{} changed while hashing", path.display()));
        }

        stamps.push((path.clone(), stamp(&info)));
    }

    Ok(stamps)
}

/// Content hashes of `paths` via `sha256sum` (the unoptimized dev build hashes slowly in-process).
fn content_hashes(paths: &[&PathBuf]) -> Result<Vec<String>, String> {
    let mut hashes = Vec::with_capacity(paths.len());

    for batch in paths.chunks(256) {
        let out = std::process::Command::new("sha256sum")
            .args(["-z", "--"])
            .args(batch.iter().map(|path| path.as_os_str()))
            .output()
            .map_err(|e| format!("sha256sum: {e}"))?;

        if !out.status.success() {
            let message = String::from_utf8_lossy(&out.stderr);

            return Err(format!("sha256sum failed: {}", message.trim()));
        }

        let mut records = out.stdout.split_inclusive(|byte| *byte == 0);
        for path in batch {
            let record = records
                .next()
                .and_then(|record| record.strip_suffix(&[0]))
                .ok_or("incomplete sha256sum output")?;
            let (hash, named) = record.split_at_checked(64).ok_or("bad sha256sum output")?;
            if !hash.iter().all(u8::is_ascii_hexdigit)
                || named.strip_prefix(b"  ") != Some(path.as_os_str().as_bytes())
            {
                return Err("sha256sum output does not match the requested input".into());
            }

            hashes.push(
                std::str::from_utf8(hash)
                    .map_err(|error| error.to_string())?
                    .to_owned(),
            );
        }

        if records.next().is_some() {
            return Err("unexpected sha256sum output".into());
        }
    }

    Ok(hashes)
}

fn files_below(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let error = |e| format!("{}: {e}", dir.display());
    for entry in std::fs::read_dir(dir).map_err(error)? {
        let entry = entry.map_err(error)?;
        let path = entry.path();
        let kind = entry.file_type().map_err(error)?;
        if kind.is_dir() {
            files_below(&path, out)?;
        } else if kind.is_file()
            || (kind.is_symlink() && std::fs::metadata(&path).map_err(error)?.is_file())
        {
            out.push(path);
        }
    }
    Ok(())
}

/// Hash the external runtime inputs: tools, fixtures, drivers (Nix store paths by name only).
pub fn add_external(digest: &mut Sha256) -> Result<(), String> {
    let mut paths: Vec<PathBuf> = [
        "/bin/sh",
        "/etc/vulkan/icd.d",
        "/run/current-system",
        "/run/opengl-driver",
        "/usr/share/vulkan/icd.d",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    paths.extend(
        RUNTIME_TOOLS
            .iter()
            .filter_map(|name| crate::common::process::which(name)),
    );

    for &name in EXTERNAL_FIXTURES {
        let value = std::env::var(name).unwrap_or_default();
        paths.extend(
            value
                .split(':')
                .filter(|p| !p.is_empty())
                .map(PathBuf::from),
        );
    }

    add_external_paths(digest, paths)
}

/// Record filesystem inputs, including the absence of an optional search path.
pub(super) fn add_external_paths(
    digest: &mut Sha256,
    mut paths: Vec<PathBuf>,
) -> Result<(), String> {
    paths.sort_unstable();
    paths.dedup();

    for path in paths {
        digest.update(path.as_os_str().as_encoded_bytes());
        digest.update(&[0]);
        let resolved = match std::fs::canonicalize(&path) {
            Ok(path) => path,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                digest.update(b"missing\0");
                continue;
            }
            Err(error) => return Err(format!("{}: {error}", path.display())),
        };

        digest.update(resolved.as_os_str().as_encoded_bytes());
        digest.update(&[0]);

        if resolved.starts_with("/nix/store") {
            continue;
        }

        let mut files = Vec::new();

        if resolved.is_dir() {
            files_below(&resolved, &mut files)?;
        } else {
            files.push(resolved);
        }

        add_files(digest, &files)?;
    }

    Ok(())
}
