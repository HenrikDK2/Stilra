//! The dev-environment cache key: SHA-256 over the worktree root, every Nix input path with its
//! kind, each symlink spelling along the way, and file contents. Dangling links, cycles, special
//! files and unreadable inputs fail instead of producing a key.

use crate::common::sha256::{Sha256, sha256};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

const REQUIRED: &[&str] = &["flake.nix", "flake.lock", "tools/scripts/dev/mold-linker"];
const ERROR: &str = "tools/scripts/dev/dev";

/// The first 16 hex digits of the key, or the message explaining why there is none.
pub fn key(root: &Path) -> Result<String, String> {
    for path in REQUIRED {
        if !root.join(path).is_file() {
            return Err(format!(
                "{ERROR}: required input is not a regular file: {path}"
            ));
        }
    }
    let mut paths = Vec::new();
    for start in REQUIRED.iter().copied().chain(["nix"]) {
        walk(root, start.as_bytes().to_vec(), &mut Vec::new(), &mut paths)?;
    }
    paths.sort();
    let mut stream = b"stilra-dev-env-v3\0root\0".to_vec();
    record(&mut stream, root.as_os_str().as_bytes());
    let mut files = Vec::new();
    for path in &paths {
        let full = root.join(std::ffi::OsStr::from_bytes(path));
        if full.symlink_metadata().is_ok_and(|meta| meta.is_symlink()) {
            links(root, &full, 0, &mut stream)?;
        }
        let kind = match std::fs::metadata(&full) {
            Ok(meta) if meta.is_file() => "file",
            Ok(meta) if meta.is_dir() => "directory",
            _ => {
                return Err(format!(
                    "{ERROR}: unsupported or unreadable input: {}",
                    show(path)
                ));
            }
        };
        if kind == "file" {
            files.push(path);
        }
        record(&mut stream, kind.as_bytes());
        record(&mut stream, path);
    }
    record(&mut stream, b"contents");
    for path in files {
        let full = root.join(std::ffi::OsStr::from_bytes(path));
        let bytes = std::fs::read(&full)
            .map_err(|error| format!("{ERROR}: cannot read input {}: {error}", show(path)))?;
        stream.extend_from_slice(sha256(&bytes).as_bytes());
        stream.extend_from_slice(b"  ");
        record(&mut stream, path);
    }
    let mut digest = Sha256::default();
    digest.update(&stream);
    Ok(digest.hex()[..16].to_string())
}

fn show(path: &[u8]) -> String {
    String::from_utf8_lossy(path).into_owned()
}

fn record(stream: &mut Vec<u8>, field: &[u8]) {
    stream.extend_from_slice(field);
    stream.push(0);
}

/// `find -L PATH`: every path below, following links, failing on loops and unreadable entries.
fn walk(
    root: &Path,
    path: Vec<u8>,
    ancestors: &mut Vec<(u64, u64)>,
    out: &mut Vec<Vec<u8>>,
) -> Result<(), String> {
    let full = root.join(std::ffi::OsStr::from_bytes(&path));
    let meta = std::fs::metadata(&full)
        .map_err(|error| format!("{ERROR}: cannot follow input {}: {error}", show(&path)))?;
    out.push(path.clone());
    if !meta.is_dir() {
        return Ok(());
    }
    let identity = (meta.dev(), meta.ino());
    if ancestors.contains(&identity) {
        return Err(format!(
            "{ERROR}: file system loop at input {}",
            show(&path)
        ));
    }
    let entries = std::fs::read_dir(&full)
        .map_err(|error| format!("{ERROR}: cannot list input {}: {error}", show(&path)))?;
    ancestors.push(identity);
    for entry in entries {
        let entry = entry.map_err(|error| format!("{ERROR}: {}: {error}", show(&path)))?;
        let mut child = path.clone();
        child.push(b'/');
        child.extend_from_slice(entry.file_name().as_bytes());
        walk(root, child, ancestors, out)?;
    }
    ancestors.pop();
    Ok(())
}

/// Record each symlink on the way to `path` (and recursively along each target), then its
/// canonical form.
fn links(root: &Path, path: &Path, depth: usize, stream: &mut Vec<u8>) -> Result<(), String> {
    let text = path.as_os_str().as_bytes();
    if depth >= 40 {
        return Err(format!(
            "{ERROR}: cyclic or excessive input symlink: {}",
            show(text)
        ));
    }
    let path = if text.starts_with(b"/") {
        path.to_path_buf()
    } else {
        root.join(path)
    };
    let full = path.as_os_str().as_bytes();
    let mut parts: Vec<&[u8]> = full[1..].split(|byte| *byte == b'/').collect();
    if parts.len() > 1 && parts.last().is_some_and(|part| part.is_empty()) {
        parts.pop();
    }
    let mut prefix = Vec::new();
    for part in parts.into_iter().filter(|_| full.len() > 1) {
        prefix.push(b'/');
        prefix.extend_from_slice(part);
        let at = PathBuf::from(std::ffi::OsStr::from_bytes(&prefix));
        if !at.symlink_metadata().is_ok_and(|meta| meta.is_symlink()) {
            continue;
        }
        let target = std::fs::read_link(&at)
            .map_err(|error| format!("{ERROR}: cannot read link {}: {error}", show(&prefix)))?;
        record(stream, b"link");
        record(stream, &prefix);
        record(stream, target.as_os_str().as_bytes());
        let parent = &prefix[..prefix.iter().rposition(|byte| *byte == b'/').unwrap_or(0)];
        let next = if target.as_os_str().as_bytes().starts_with(b"/") {
            target
        } else {
            let mut joined = parent.to_vec();
            joined.push(b'/');
            joined.extend_from_slice(target.as_os_str().as_bytes());
            PathBuf::from(std::ffi::OsStr::from_bytes(&joined))
        };
        links(root, &next, depth + 1, stream)?;
    }
    record(stream, b"resolved");
    record(stream, full);
    let canonical = std::fs::canonicalize(&path)
        .map_err(|error| format!("realpath: {}: {error}", show(full)))?;
    record(stream, canonical.as_os_str().as_bytes());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::key;
    use stilra_tool_common::testing::TempDir;

    #[test]
    fn key_follows_contents_and_names() {
        let dir = TempDir::new("dev-key");
        for name in [
            "flake.nix",
            "flake.lock",
            "tools/scripts/dev/mold-linker",
            "nix/a.nix",
        ] {
            dir.write(name, "x");
        }
        let first = key(dir.path()).unwrap();
        assert_eq!(first.len(), 16);
        assert_eq!(key(dir.path()).unwrap(), first);
        dir.write("nix/a.nix", "y");
        assert_ne!(key(dir.path()).unwrap(), first);
        std::os::unix::fs::symlink("missing", dir.path().join("nix/dangling")).unwrap();
        assert!(key(dir.path()).is_err());
    }
}
