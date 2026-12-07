//! Filesystem tree operations for worker threads.

use std::{
    fs::{self, DirBuilder, File, FileTimes, OpenOptions},
    io::{self, Read},
    os::unix::fs::{DirBuilderExt, PermissionsExt, symlink},
    path::{Path, PathBuf},
};

/// Checks the directory entry itself, including dangling links. Other lookup errors propagate.
pub fn entry_exists(path: &Path) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// Private staging directory beside a destination. Dropping it removes its contents.
///
/// ```no_run
/// let stage = stilra_os::file_tree::Stage::beside(std::path::Path::new("/tmp/output"))?;
/// let payload = stage.path().join("payload");
/// std::fs::write(payload, b"data")?;
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct Stage(PathBuf);

impl Stage {
    pub fn beside(destination: &Path) -> io::Result<Self> {
        let parent = destination
            .parent()
            .ok_or_else(|| io::Error::other("Destination has no parent"))?;
        Self::with_prefix(parent, ".files-part-")
    }

    /// Create staging with a caller-provided hidden filename prefix.
    pub fn with_prefix(parent: &Path, prefix: &str) -> io::Result<Self> {
        Self::private_directory(parent, prefix).map(Self)
    }

    fn private_directory(parent: &Path, prefix: &str) -> io::Result<PathBuf> {
        if !prefix.starts_with('.') || prefix.contains('/') {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid staging prefix",
            ));
        }

        loop {
            let path = parent.join(format!("{prefix}{}", crate::random::hex(12)?));

            match DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(path),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Remove staged data and report any recovery directory left on disk.
    pub fn cleanup(mut self) -> io::Result<()> {
        remove_stage(&std::mem::take(&mut self.0))
    }

    /// Move the source aside on its own filesystem while the caller publishes a copy.
    /// Restore it on failure. Only a successful publication permits recursive cleanup.
    pub fn retire_after_copy(
        source: &Path,
        publish: impl FnOnce(&Path) -> io::Result<()>,
    ) -> io::Result<Self> {
        let parent = source.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let name = source.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        let directory = Self::private_directory(parent, ".files-move-")?;
        let held = directory.join(name);

        if let Err(error) = stilra_sys::rename::exclusive(source, &held) {
            let _ = fs::remove_dir(directory);
            return Err(error);
        }

        // This directory owns the only original until publication succeeds.
        // Leave it recoverable if another writer occupies the old name.
        if let Err(error) = publish(&held) {
            stilra_sys::rename::exclusive(&held, source).map_err(|restore| {
                io::Error::other(format!(
                    "{error}; could not restore {}: {restore}; original kept at {}",
                    source.display(),
                    held.display()
                ))
            })?;
            fs::remove_dir(directory)?;
            return Err(error);
        }

        Ok(Self(directory))
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = remove_stage(&self.0);
        }
    }
}

fn remove_stage(path: &Path) -> io::Result<()> {
    if fs::remove_dir_all(path).is_ok() {
        return Ok(());
    }

    make_directories_writable(path);

    fs::remove_dir_all(path).map_err(|error| {
        io::Error::other(format!("Could not clean up {}: {error}", path.display()))
    })
}

fn make_directories_writable(path: &Path) {
    if path
        .symlink_metadata()
        .is_ok_and(|metadata| metadata.is_dir())
    {
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));

        if let Ok(entries) = fs::read_dir(path) {
            for entry in entries.flatten() {
                make_directories_writable(&entry.path());
            }
        }
    }
}

/// Chunking and durability policy for a destination.
///
/// ```
/// let options = stilra_os::file_tree::CopyOptions::default().removable();
/// ```
pub struct CopyOptions {
    chunk_bytes: u64,
    sync: bool,
}

impl Default for CopyOptions {
    fn default() -> Self {
        Self {
            chunk_bytes: 8 * 1024 * 1024,
            sync: false,
        }
    }
}

impl CopyOptions {
    pub fn removable(self) -> Self {
        Self {
            chunk_bytes: 1024 * 1024,
            sync: true,
        }
    }
}

/// Copy a tree into a fresh path inside a private staging directory.
/// Links are copied as links. The caller owns cleanup after an error.
///
/// ```no_run
/// use std::path::Path;
/// use stilra_os::file_tree::{CopyOptions, Stage, copy};
/// let stage = Stage::beside(Path::new("/tmp/output"))?;
/// let options = CopyOptions::default();
/// copy(Path::new("/tmp/input"), &stage.path().join("payload"), &options, &|_| Ok(()))?;
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn copy(
    source: &Path,
    destination: &Path,
    options: &CopyOptions,
    checkpoint: &impl Fn(u64) -> io::Result<()>,
) -> io::Result<()> {
    checkpoint(0)?;
    let metadata = fs::symlink_metadata(source)?;
    let kind = metadata.file_type();

    if kind.is_symlink() {
        return symlink(fs::read_link(source)?, destination);
    }

    let output = if kind.is_dir() {
        fs::create_dir(destination)?;

        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy(
                &entry.path(),
                &destination.join(entry.file_name()),
                options,
                checkpoint,
            )?;
        }

        File::open(destination)?
    } else if kind.is_file() {
        let mut input = File::open(source)?;
        let mut output = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(destination)?;
        loop {
            let copied = io::copy(&mut (&mut input).take(options.chunk_bytes), &mut output)?;
            checkpoint(copied)?;

            if copied == 0 {
                break;
            }
        }

        output
    } else {
        return Err(io::Error::new(io::ErrorKind::Unsupported, "Special file"));
    };

    let times = FileTimes::new()
        .set_accessed(metadata.accessed()?)
        .set_modified(metadata.modified()?);
    output.set_times(times)?;
    output.set_permissions(metadata.permissions())?;

    if options.sync {
        output.sync_all()?;
    }

    Ok(())
}

/// Remove a file, symlink or tree without following a final symlink.
pub fn remove(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_move_restores_the_original_entry() {
        let stage = Stage::with_prefix(Path::new("/tmp"), ".move-test-").unwrap();
        let source = stage.path().join("notes");
        fs::write(&source, b"fixture").unwrap();
        let result = Stage::retire_after_copy(&source, |held| {
            assert!(!entry_exists(&source)?);
            assert_eq!(fs::read(held)?, b"fixture");
            Err(io::ErrorKind::Interrupted.into())
        });
        assert_eq!(result.err().unwrap().kind(), io::ErrorKind::Interrupted);
        assert_eq!(fs::read(source).unwrap(), b"fixture");
        assert_eq!(fs::read_dir(stage.path()).unwrap().count(), 1);
    }
}
