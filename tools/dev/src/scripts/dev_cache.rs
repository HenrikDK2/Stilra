//! The changes made by sourcing the generated environment, keyed to its input and caller.
//! Inherited exports are reconstructed from the current caller.

use super::dev_env::Env;
use crate::common::sha256::Sha256;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

const VOLATILE: &[&str] = &["PWD", "OLDPWD", "_", "SHLVL"];
const KEEP: usize = 16;

fn entry_path(root: &Path, file: &str, env: &Env) -> Option<PathBuf> {
    let contents = std::fs::read(root.join(file)).ok()?;
    let mut digest = Sha256::default();

    digest.update(b"dev-env-delta-v2\0");
    digest.update(file.as_bytes());
    digest.update(&[0]);
    digest.update(&contents);
    digest.update(&[0]);

    for (name, value) in env {
        if !VOLATILE.contains(&name.to_string_lossy().as_ref()) {
            digest.update(name.as_bytes());
            digest.update(b"=");
            digest.update(value.as_bytes());
            digest.update(b"\0");
        }
    }

    Some(root.join(format!(".target/dev-env/envdelta-{}", &digest.hex()[..16])))
}

pub fn load(root: &Path, file: &str, env: &Env) -> Option<Env> {
    let bytes = std::fs::read(entry_path(root, file, env)?).ok()?;
    apply_delta(env, &bytes)
}

fn apply_delta(env: &Env, bytes: &[u8]) -> Option<Env> {
    let body = bytes.strip_prefix(b"delta-v2\0")?;
    let mut result = env.clone();
    let mut names = std::collections::BTreeSet::new();
    for entry in body.split_inclusive(|byte| *byte == 0) {
        let entry = entry.strip_suffix(&[0])?;
        let end = entry
            .iter()
            .position(|byte| *byte == b'=')
            .unwrap_or(entry.len());
        let name = OsString::from_vec(entry[..end].to_vec());
        if name.is_empty() || !names.insert(name.clone()) {
            return None;
        }

        if end == entry.len() {
            result.remove(&name);
        } else {
            result.insert(name, OsString::from_vec(entry[end + 1..].to_vec()));
        }
    }
    Some(result)
}

fn delta(env: &Env, shell: &Env) -> Vec<u8> {
    let mut bytes = b"delta-v2\0".to_vec();

    for (name, value) in shell
        .iter()
        .filter(|(name, value)| env.get(*name) != Some(*value))
    {
        bytes.extend(name.as_bytes());
        bytes.push(b'=');
        bytes.extend(value.as_bytes());
        bytes.push(0);
    }

    for name in env.keys().filter(|name| !shell.contains_key(*name)) {
        bytes.extend(name.as_bytes());
        bytes.push(0);
    }
    bytes
}

pub fn store(root: &Path, file: &str, env: &Env, shell: &Env) {
    let Some(path) = entry_path(root, file, env) else {
        return;
    };

    if let Some(dir) = path.parent()
        && let Err(error) = retire_legacy_entries(dir)
    {
        eprintln!(
            "{}: could not retire environment snapshots: {error}",
            dir.display()
        );
    }

    if let Err(error) = crate::common::persist::write_private(&path, &delta(env, shell)) {
        eprintln!(
            "{}: could not cache environment changes: {error}",
            path.display()
        );
    }

    prune(path.parent());
}

fn legacy_name(name: &OsStr) -> bool {
    let Some(name) = name
        .to_str()
        .and_then(|name| name.strip_prefix("envcache-"))
    else {
        return false;
    };

    let (digest, temporary) = name.split_once(".tmp").unwrap_or((name, ""));
    digest.len() == 16
        && digest
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        && (digest == name || temporary.parse::<u32>().is_ok_and(|pid| pid != 0))
}

fn retire_legacy_entries(dir: &Path) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if legacy_name(&entry.file_name()) && entry.file_type()?.is_file() {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

/// Keep the newest `KEEP` entries: callers whose environment varies per call would pile them up.
fn prune(dir: Option<&Path>) {
    let Some(listing) = dir.and_then(|d| std::fs::read_dir(d).ok()) else {
        return;
    };
    let mut entries: Vec<_> = listing
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("envdelta-"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();

    entries.sort_unstable();
    let excess = entries.len().saturating_sub(KEEP);

    for (_, old) in entries.into_iter().take(excess) {
        let _ = std::fs::remove_file(old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn unchanged_inherited_values_stay_out_of_the_environment_cache() {
        let caller = Env::from([
            ("UNRELATED".into(), "fixture-secret".into()),
            ("REMOVE".into(), "other".into()),
            ("CHANGE".into(), "before".into()),
        ]);
        let sourced = Env::from([
            ("UNRELATED".into(), "fixture-secret".into()),
            ("CHANGE".into(), "after".into()),
            ("ADD".into(), "value".into()),
        ]);
        let saved = delta(&caller, &sourced);
        assert!(
            !saved
                .windows("UNRELATED".len())
                .any(|part| part == b"UNRELATED")
        );
        assert!(
            !saved
                .windows("fixture-secret".len())
                .any(|part| part == b"fixture-secret")
        );
        assert_eq!(apply_delta(&caller, &saved).unwrap(), sourced);
        assert!(apply_delta(&caller, &saved[..saved.len() - 1]).is_none());
    }

    #[test]
    fn migration_retires_full_snapshots_and_publishes_private_deltas() {
        let scratch =
            crate::common::persist::Scratch::new(&std::env::temp_dir(), "dev-cache").unwrap();
        let root = scratch.path();
        let dir = root.join(".target/dev-env");
        fs::create_dir_all(&dir).unwrap();
        fs::write(root.join("input.sh"), b"fixture").unwrap();
        let snapshot = dir.join("envcache-abcdef1234567890");
        let interrupted = snapshot.with_extension("tmp42");
        let unrelated = dir.join("envcache-notes");
        for path in [&snapshot, &interrupted, &unrelated] {
            fs::write(path, b"synthetic snapshot").unwrap();
        }

        let env = Env::new();
        let shell = Env::from([("ADDED".into(), "fixture-value".into())]);
        let record = entry_path(root, "input.sh", &env).unwrap();
        fs::write(&record, b"incomplete old delta").unwrap();
        fs::set_permissions(&record, fs::Permissions::from_mode(0o644)).unwrap();
        store(root, "input.sh", &env, &shell);
        assert_eq!(
            fs::metadata(record).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(load(root, "input.sh", &env), Some(shell));
        assert!(!snapshot.exists());
        assert!(!interrupted.exists());
        assert!(unrelated.is_file());
    }
}
