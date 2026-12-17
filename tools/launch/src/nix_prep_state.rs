//! Input identity and atomic completion records for cloud Nix preparation.

use crate::common::Result;
use crate::common::sha256::Sha256;
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

const MAX_LINK_DEPTH: usize = 40;
const STORE: &str = "/nix/store/";

/// Test seam: forces one class of failure so every error path stays reproducible.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    None,
    Open,
    Iterdir,
    Replace,
}

impl Fault {
    pub fn parse(name: &str) -> Self {
        match name {
            "open" => Self::Open,
            "iterdir" => Self::Iterdir,
            "replace" => Self::Replace,
            _ => Self::None,
        }
    }
}

fn feed(digest: &mut Sha256, parts: &[&[u8]]) {
    for part in parts {
        digest.update(part);
    }
}

pub fn io_error(path: &Path, error: &std::io::Error) -> String {
    format!("{}: {error}", path.display())
}

fn input_links(digest: &mut Sha256, path: &Path, depth: usize) -> Result<()> {
    if depth >= MAX_LINK_DEPTH {
        return Err(format!(
            "cyclic or excessive Nix input symlink: {}",
            path.display()
        ));
    }

    let path = std::path::absolute(path).map_err(|error| io_error(path, &error))?;
    let mut prefix = PathBuf::new();

    for part in path.components() {
        prefix.push(part);

        if part == Component::RootDir || !prefix.is_symlink() {
            continue;
        }

        let target = fs::read_link(&prefix).map_err(|error| io_error(&prefix, &error))?;
        feed(
            digest,
            &[
                b"link\0",
                prefix.as_os_str().as_bytes(),
                b"\0",
                target.as_os_str().as_bytes(),
                b"\0",
            ],
        );
        let parent = prefix.parent().unwrap_or(&prefix);
        input_links(digest, &parent.join(&target), depth + 1)?;
    }

    let resolved = fs::canonicalize(&path).map_err(|error| io_error(&path, &error))?;
    feed(
        digest,
        &[
            b"resolved\0",
            path.as_os_str().as_bytes(),
            b"\0",
            resolved.as_os_str().as_bytes(),
            b"\0",
        ],
    );

    Ok(())
}

fn file_digest(path: &Path) -> Result<[u8; 32]> {
    let mut source = File::open(path).map_err(|error| io_error(path, &error))?;
    let mut contents = Sha256::default();
    let mut block = vec![0u8; 64 * 1024];

    loop {
        let read = source
            .read(&mut block)
            .map_err(|error| io_error(path, &error))?;

        if read == 0 {
            return Ok(contents.finish());
        }

        contents.update(&block[..read]);
    }
}

struct Walk<'a> {
    root: &'a Path,
    fault: Fault,
}

impl Walk<'_> {
    fn tree(&self, digest: &mut Sha256, path: &Path, ancestors: &[(u64, u64)]) -> Result<()> {
        let mut metadata = fs::symlink_metadata(path).map_err(|error| io_error(path, &error))?;

        if metadata.file_type().is_symlink() {
            input_links(digest, path, 0)?;
            metadata = fs::metadata(path).map_err(|error| io_error(path, &error))?;
        }

        let mut name = path
            .strip_prefix(self.root)
            .unwrap_or(path)
            .as_os_str()
            .as_bytes()
            .to_vec();
        name.push(0);

        if metadata.is_dir() {
            self.directory(
                digest,
                path,
                &name,
                (metadata.dev(), metadata.ino()),
                ancestors,
            )
        } else if metadata.is_file() {
            self.file(digest, path, &name)
        } else {
            Err(format!("unsupported Nix input: {}", path.display()))
        }
    }

    fn directory(
        &self,
        digest: &mut Sha256,
        path: &Path,
        name: &[u8],
        identity: (u64, u64),
        ancestors: &[(u64, u64)],
    ) -> Result<()> {
        if ancestors.contains(&identity) {
            return Err(format!("cyclic Nix input directory: {}", path.display()));
        }

        feed(digest, &[b"directory\0", name]);

        if self.fault == Fault::Iterdir {
            return Err("fixture input failure".into());
        }

        let mut children: Vec<PathBuf> = fs::read_dir(path)
            .and_then(|entries| entries.map(|entry| entry.map(|e| e.path())).collect())
            .map_err(|error| io_error(path, &error))?;
        children.sort_unstable();
        let lineage = [ancestors, &[identity]].concat();

        for child in children {
            self.tree(digest, &child, &lineage)?;
        }

        Ok(())
    }

    fn file(&self, digest: &mut Sha256, path: &Path, name: &[u8]) -> Result<()> {
        if self.fault == Fault::Open {
            return Err("fixture input failure".into());
        }

        feed(digest, &[b"file\0", name, &file_digest(path)?, b"\0"]);

        Ok(())
    }
}

/// Hash of everything that decides which sources must be in the store.
pub fn input_key(root: &Path, installable: &str, fault: Fault) -> Result<String> {
    let mut digest = Sha256::default();
    feed(
        &mut digest,
        &[b"stilra-nix-prep-v2\0", installable.as_bytes(), b"\0"],
    );
    let walk = Walk { root, fault };

    for name in ["flake.nix", "flake.lock", "nix"] {
        let path = root.join(name);

        if name != "nix" && !path.is_file() {
            return Err(format!(
                "required Nix input is not a regular file: {}",
                path.display()
            ));
        }

        walk.tree(&mut digest, &path, &[])?;
    }

    Ok(digest.hex())
}

/// Exclusive lock held until the returned file is dropped.
pub fn preparation_lock(directory: &Path) -> Result<File> {
    fs::create_dir_all(directory).map_err(|error| io_error(directory, &error))?;
    let path = directory.join(".cloud-nix-prep.lock");
    let lock = OpenOptions::new()
        .append(true)
        .create(true)
        .open(&path)
        .map_err(|error| io_error(&path, &error))?;
    lock.lock().map_err(|error| io_error(&path, &error))?;

    Ok(lock)
}

pub fn required_store_path(path: &str) -> Result<String> {
    let name = path.strip_prefix(STORE).unwrap_or("");

    if name.is_empty() || name.contains('/') || path.chars().any(char::is_whitespace) {
        return Err(format!("unresolved Nix store path: {path:?}"));
    }

    Ok(path.to_string())
}
