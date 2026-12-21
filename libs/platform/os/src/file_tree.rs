//! Filesystem tree operations for worker threads.

use std::{
    fs::{self, DirBuilder, File, FileTimes, Metadata, OpenOptions},
    io,
    os::{
        fd::AsRawFd,
        unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt, symlink},
    },
    path::{Path, PathBuf},
};

mod attributes;
mod contents;
mod relocate;
mod remove;
pub use attributes::{acl_group_mode, copy_access};
pub use contents::copy_contents;
pub use relocate::relocate;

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

    /// Leave the directory and its contents on disk for recovery by the caller.
    pub fn preserve(mut self) -> PathBuf {
        std::mem::take(&mut self.0)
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
    remove_protected(path).map_err(|error| {
        io::Error::other(format!("Could not clean up {}: {error}", path.display()))
    })
}

/// [`remove`] for a tree whose complete deletion was requested: folders the user owns
/// but may not write to are made writable when they block it.
pub fn remove_protected(path: &Path) -> io::Result<()> {
    match remove::remove(path) {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {}
        result => return result,
    }

    remove::refuse_mounts(path)?;
    make_directories_writable(path);

    remove::remove(path)
}

fn make_directories_writable(path: &Path) {
    let Ok(metadata) = path.symlink_metadata() else {
        return;
    };

    if !metadata.is_dir() {
        return;
    }

    make_directories_writable_on_device(path, metadata.dev());
}

fn make_directories_writable_on_device(path: &Path, root_dev: u64) {
    let dir = match stilra_sys::fs::open_directory(path) {
        Ok(dir) => dir,
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            let Ok(meta) = path.symlink_metadata() else {
                return;
            };

            if !meta.is_dir() || remove::crosses_device(root_dev, meta.dev()) {
                return;
            }

            let _ = stilra_sys::fs::update_mode(path, 0o700, 0o700);
            let Ok(dir) = stilra_sys::fs::open_directory(path) else {
                return;
            };
            dir
        }
        Err(_) => return,
    };

    let Ok(meta) = dir.metadata() else {
        return;
    };

    if remove::crosses_device(root_dev, meta.dev()) {
        return;
    }

    let _ = dir.set_permissions(fs::Permissions::from_mode(0o700));

    if let Ok(entries) = fs::read_dir(format!("/proc/self/fd/{}", dir.as_raw_fd())) {
        for entry in entries.flatten() {
            make_directories_writable_on_device(&entry.path(), root_dev);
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
    keep_holes: bool,
}

impl Default for CopyOptions {
    fn default() -> Self {
        Self {
            chunk_bytes: 8 * 1024 * 1024,
            sync: false,
            keep_holes: true,
        }
    }
}

impl CopyOptions {
    /// Maximum bytes copied before the caller can check cancellation.
    pub fn chunk_bytes(&self) -> u64 {
        self.chunk_bytes
    }

    /// Whether a completed destination must be synchronized before publication.
    pub fn sync(&self) -> bool {
        self.sync
    }

    pub fn removable(self) -> Self {
        Self {
            chunk_bytes: 1024 * 1024,
            sync: true,
            ..self
        }
    }

    /// Write every byte in order, for destinations that may not support anything else.
    pub fn sequential(self) -> Self {
        Self {
            keep_holes: false,
            ..self
        }
    }
}

/// Copy a tree into a fresh path inside a private staging directory.
/// Links are copied as links; special permission bits are not copied.
/// The caller owns cleanup after an error.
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

    let (input, output) = if kind.is_dir() {
        let input = stilra_sys::fs::open_directory(source)?;
        check_identity(&metadata, &input)?;
        DirBuilder::new().mode(0o700).create(destination)?;

        for entry in fs::read_dir(format!("/proc/self/fd/{}", input.as_raw_fd()))? {
            let entry = entry?;
            copy(
                &entry.path(),
                &destination.join(entry.file_name()),
                options,
                checkpoint,
            )?;
        }

        (input, stilra_sys::fs::open_directory(destination)?)
    } else if kind.is_file() {
        let mut input = stilra_sys::fs::open_regular(source)?;
        check_identity(&metadata, &input)?;
        let mut output = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(destination)?;
        copy_contents(&mut input, &mut output, options, checkpoint)?;

        (input, output)
    } else {
        return Err(io::Error::new(io::ErrorKind::Unsupported, "Special file"));
    };

    let times = FileTimes::new()
        .set_accessed(metadata.accessed()?)
        .set_modified(metadata.modified()?);
    output.set_times(times)?;
    copy_access(&input, &output, metadata.mode() & 0o777)?;

    if options.sync {
        output.sync_all()?;
    }

    Ok(())
}

fn check_identity(expected: &Metadata, file: &File) -> io::Result<()> {
    let opened = file.metadata()?;
    if (expected.dev(), expected.ino()) != (opened.dev(), opened.ino()) {
        return Err(io::Error::other("Source changed during copy"));
    }
    Ok(())
}

pub use remove::{crosses_device, mount_inside, refuse_mounts, refuse_mounts_with, remove};

#[cfg(test)]
#[path = "file_tree/tests.rs"]
mod tests;
