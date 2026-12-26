//! Base executables cached by (commit, crate, profile, head's bench sources): a rerun of an
//! unchanged comparison skips the worktree reset, the overlay and cargo entirely.

use super::tree::{HARNESS, HOST_MODULE};
use crate::common::{Result, repo};
use std::collections::BTreeMap;
use std::collections::hash_map::DefaultHasher;
use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Key the exact base build, including the compiler reached from that worktree.
pub fn entry(
    commit: &str,
    package: &str,
    profile: &str,
    base_root: &Path,
    head_root: &Path,
    directory: &Path,
) -> Result<PathBuf> {
    let mut hasher = DefaultHasher::new();
    ("bench-cache-v2", commit, package, profile).hash(&mut hasher);
    for command in ["cargo", "rustc"] {
        let version = Command::new(command)
            .arg("-vV")
            .current_dir(base_root)
            .output()
            .map_err(|error| format!("{command}: {error}"))?;
        if !version.status.success() {
            return Err(format!(
                "{command} -vV: {}",
                String::from_utf8_lossy(&version.stderr)
            ));
        }
        version.stdout.hash(&mut hasher);
    }
    let bindings = std::env::vars_os().collect::<BTreeMap<_, _>>();
    for (name, value) in bindings.iter().filter(|(name, _)| build_variable(name)) {
        (name, value).hash(&mut hasher);
    }
    for ancestor in base_root.ancestors() {
        let config = ancestor.join(".cargo");
        for name in ["config", "config.toml"] {
            hash_tree(&config.join(name), &mut hasher)?;
        }
    }
    let cargo_home = bindings
        .get(OsStr::new("CARGO_HOME"))
        .map(PathBuf::from)
        .or_else(|| {
            bindings
                .get(OsStr::new("HOME"))
                .map(|home| Path::new(home).join(".cargo"))
        });
    if let Some(home) = cargo_home {
        for name in ["config", "config.toml"] {
            hash_tree(&home.join(name), &mut hasher)?;
        }
    }
    for part in [
        PathBuf::from(HARNESS),
        PathBuf::from(HOST_MODULE),
        directory.join("benches"),
        directory.join("Cargo.toml"),
    ] {
        hash_tree(&head_root.join(part), &mut hasher)?;
    }
    Ok(repo::root()
        .join(".target/b/cache")
        .join(format!("{package}-{:016x}", hasher.finish())))
}

fn build_variable(name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    [
        "RUST",
        "CARGO_BUILD_",
        "CARGO_ENCODED_RUSTFLAGS",
        "CARGO_TARGET_",
        "CARGO_PROFILE_",
        "CC",
        "CFLAGS",
        "AR",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix))
        || matches!(
            name.as_ref(),
            "PATH" | "NIX_CFLAGS_COMPILE" | "NIX_LDFLAGS" | "LD_LIBRARY_PATH"
        )
}

fn hash_tree(path: &Path, hasher: &mut DefaultHasher) -> Result<()> {
    path.file_name().hash(hasher);
    let mut read = || -> std::io::Result<()> {
        match fs::symlink_metadata(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false.hash(hasher),
            Err(error) => return Err(error),
            Ok(meta) if meta.is_dir() => {
                let mut children = fs::read_dir(path)?.collect::<std::io::Result<Vec<_>>>()?;
                children.sort_by_key(std::fs::DirEntry::file_name);
                for child in children {
                    hash_tree(&child.path(), hasher).map_err(std::io::Error::other)?;
                }
            }
            Ok(meta) if meta.is_file() || meta.is_symlink() => fs::read(path)?.hash(hasher),
            Ok(_) => return Err(std::io::Error::other("not a file or directory")),
        }
        Ok(())
    };
    read().map_err(|error| format!("{}: {error}", path.display()))
}

// Cargo reuses an executable path across source revisions. Hash the contents
// without keeping entire binaries in memory.
fn digest(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut file = fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut hash = crate::common::sha256::Sha256::default();
    let mut buf = [0; 16384];
    loop {
        let count = file.read(&mut buf).ok()?;
        if count == 0 {
            return Some(hash.hex());
        }
        hash.update(&buf[..count]);
    }
}

/// A malformed, legacy, partial or stale manifest is always a cache miss.
pub fn load(entry: &Path) -> Option<BTreeMap<String, PathBuf>> {
    let text = fs::read_to_string(entry).ok()?;
    let mut lines = text.lines();
    let count = lines.next()?.parse::<usize>().ok()?;
    let mut found = BTreeMap::new();
    for line in lines {
        let (name, rest) = line.split_once('\t')?;
        let (expected, path) = rest.split_once('\t')?;
        let path = PathBuf::from(path);
        if digest(&path)? != expected {
            return None;
        }
        found.insert(name.to_owned(), path);
    }
    (count > 0 && found.len() == count).then_some(found)
}

pub fn store(entry: &Path, targets: &BTreeMap<String, PathBuf>) {
    let mut text = format!("{}\n", targets.len());
    for (name, path) in targets {
        let Some(hash) = digest(path) else {
            return;
        };
        let _ = writeln!(text, "{name}\t{hash}\t{}", path.display());
    }
    if let Some(parent) = entry.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(entry, text);
}

#[test]
fn shared_cargo_binary_must_still_match_the_cached_key() {
    let dir = std::env::temp_dir().join(format!("stilra-micro-cache-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let binary = dir.join("output");
    let a = dir.join("A");
    let b = dir.join("B");
    let targets = BTreeMap::from([("bench".to_string(), binary.clone())]);
    fs::write(&binary, b"first").unwrap();
    store(&a, &targets);
    assert_eq!(load(&a).unwrap(), targets);
    fs::write(&binary, b"other").unwrap();
    store(&b, &targets);
    assert!(load(&a).is_none());
    assert_eq!(load(&b).unwrap(), targets);
    fs::write(&a, format!("bench\t{}", binary.display())).unwrap();
    assert!(load(&a).is_none());
    fs::remove_file(binary).unwrap();
    assert!(load(&b).is_none());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn compiler_flags_and_the_optional_host_overlay_participate_in_the_key() {
    assert!(build_variable(OsStr::new("RUSTFLAGS")));
    assert!(build_variable(OsStr::new(
        "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS"
    )));
    assert!(build_variable(OsStr::new("CARGO_ENCODED_RUSTFLAGS")));
    let dir = crate::fixture_io::Scratch::new("micro-overlay-key").unwrap();
    let host = dir.path().join(HOST_MODULE);
    let fingerprint = || {
        let mut digest = DefaultHasher::new();
        hash_tree(&host, &mut digest).unwrap();
        digest.finish()
    };
    let absent = fingerprint();
    fs::create_dir_all(host.parent().unwrap()).unwrap();
    fs::write(&host, "one").unwrap();
    let original = fingerprint();
    fs::write(&host, "two").unwrap();
    assert_ne!(absent, original);
    assert_ne!(original, fingerprint());
}
