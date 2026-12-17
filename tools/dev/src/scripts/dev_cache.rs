//! The sourced dev environment, remembered per (env file, caller environment).
//!
//! Sourcing the generated `.sh` costs a bash and a re-exec (~40 ms) and always yields the same
//! variables for the same caller environment, so the result is stored as NUL-separated
//! `NAME=value` entries next to the env file. The key covers the file's path, size and
//! modification time and every caller variable except the ones that change per call. A miss
//! sources as before; a regenerated file (new stamp) never matches an old entry.

use super::dev_env::Env;
use crate::common::sha256::Sha256;
use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

const VOLATILE: &[&str] = &["PWD", "OLDPWD", "_", "SHLVL"];
const KEEP: usize = 16;

fn entry_path(root: &Path, file: &str, env: &Env) -> Option<PathBuf> {
    let meta = std::fs::metadata(root.join(file)).ok()?;
    let mut digest = Sha256::default();

    digest.update(b"dev-env-cache-v1\0");
    digest.update(file.as_bytes());
    digest.update(format!("\0{}.{}.{}\0", meta.mtime(), meta.mtime_nsec(), meta.len()).as_bytes());

    for (name, value) in env {
        if !VOLATILE.contains(&name.to_string_lossy().as_ref()) {
            digest.update(name.as_bytes());
            digest.update(b"=");
            digest.update(value.as_bytes());
            digest.update(b"\0");
        }
    }

    Some(root.join(format!(".target/dev-env/envcache-{}", &digest.hex()[..16])))
}

pub fn load(root: &Path, file: &str, env: &Env) -> Option<Env> {
    let bytes = std::fs::read(entry_path(root, file, env)?).ok()?;
    let found: Env = bytes
        .split(|byte| *byte == 0)
        .filter_map(|entry| {
            let at = entry.iter().position(|byte| *byte == b'=')?;

            Some((
                OsString::from_vec(entry[..at].to_vec()),
                OsString::from_vec(entry[at + 1..].to_vec()),
            ))
        })
        .collect();

    (!found.is_empty()).then_some(found)
}

pub fn store(root: &Path, file: &str, env: &Env, shell: &Env) {
    let Some(path) = entry_path(root, file, env) else {
        return;
    };
    let mut bytes = Vec::new();

    for (name, value) in shell {
        bytes.extend(name.as_bytes());
        bytes.push(b'=');
        bytes.extend(value.as_bytes());
        bytes.push(0);
    }

    let temp = path.with_extension(format!("tmp{}", std::process::id()));

    if std::fs::write(&temp, bytes).is_ok() && std::fs::rename(&temp, &path).is_err() {
        let _ = std::fs::remove_file(&temp);
    }

    prune(path.parent());
}

/// Keep the newest `KEEP` entries: callers whose environment varies per call would pile them up.
fn prune(dir: Option<&Path>) {
    let Some(listing) = dir.and_then(|d| std::fs::read_dir(d).ok()) else {
        return;
    };
    let mut entries: Vec<_> = listing
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("envcache-"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();

    entries.sort_unstable();
    let excess = entries.len().saturating_sub(KEEP);

    for (_, old) in entries.into_iter().take(excess) {
        let _ = std::fs::remove_file(old);
    }
}
