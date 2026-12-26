//! Private scratch directories and staged publication for repository tools.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub struct Scratch(PathBuf);

impl Scratch {
    /// Claim a directory before taking responsibility for its cleanup.
    pub fn new(parent: &Path, prefix: &str) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let mut builder = DirBuilder::new();
        builder.mode(0o700);

        loop {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!("{prefix}-{}-{number}", std::process::id()));
            match builder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0)
            && error.kind() != io::ErrorKind::NotFound
        {
            eprintln!("{}: clean up scratch directory: {error}", self.0.display());
        }
    }
}

/// Publish complete bytes in one rename. Preserve an existing regular file's permissions.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_staged(path, bytes, true)
}

/// Publish private bytes, including when replacing a previously readable file.
pub fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_staged(path, bytes, false)
}

fn write_staged(path: &Path, bytes: &[u8], preserve_permissions: bool) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let old = match fs::symlink_metadata(path) {
        Ok(info) if info.is_file() => Some(info.permissions()),
        // rename reports the native error for a directory destination.
        Ok(info) if info.is_dir() => None,
        Ok(_) => return Err(io::Error::other("expected regular output file")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };

    let scratch = Scratch::new(parent, ".stilra-write")?;
    let staged = scratch.path().join("staged");
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&staged)?;
    if preserve_permissions && let Some(permissions) = old {
        file.set_permissions(permissions)?;
    }

    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(staged, path)?;
    File::open(parent)?.sync_all()
}
