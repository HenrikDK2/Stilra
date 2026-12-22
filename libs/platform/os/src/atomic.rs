//! Crash-safe file replacement.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

/// Distinguishes temporary files of one process.
static NEXT_TEMPORARY: AtomicU64 = AtomicU64::new(0);

/// Replace a file so readers see the old or the new content, never a
/// partial one: write a unique temporary file next to it, fsync, rename.
///
/// Missing parent directories are created. An existing file keeps its
/// permissions unless [`private`](Self::private) or
/// [`exact_mode`](Self::exact_mode) is used. Data is fsynced
/// unless [`without_sync`](Self::without_sync) is set.
///
/// ```no_run
/// use stilra_os::AtomicWrite;
///
/// AtomicWrite::private("/tmp/app/state").write(b"ready\n").unwrap();
/// AtomicWrite::new("/tmp/app/log")
///     .write_with(|file| {
///         use std::io::Write;
///         writeln!(file, "line")
///     })
///     .unwrap();
/// ```
pub struct AtomicWrite {
    path: PathBuf,
    mode: Option<u32>,
    private: bool,
    /// Never take the permissions of what is at the path now.
    exact: bool,
    sync: bool,
}

impl AtomicWrite {
    /// Target `path`; new files get the default mode of the process.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            mode: None,
            private: false,
            exact: false,
            sync: true,
        }
    }

    /// Create or replace a file with owner-only read and write permissions.
    pub fn private(path: impl Into<PathBuf>) -> Self {
        Self {
            private: true,
            ..Self::new(path)
        }
    }

    /// Permission bits for a new file. Private writes always use mode 0600.
    pub fn mode(mut self, mode: u32) -> Self {
        self.mode = Some(mode);

        self
    }

    /// Create the file with exactly `mode`, and never copy the permissions
    /// of whatever is at the path now, which a symlink could point anywhere.
    /// For files written where another user controls the directory.
    pub fn exact_mode(mut self, mode: u32) -> Self {
        self.mode = Some(mode);
        self.exact = true;

        self
    }

    /// Skip the fsync for data that is cheap to rebuild, such as caches.
    pub fn without_sync(mut self) -> Self {
        self.sync = false;

        self
    }

    /// Replace the file with `bytes`.
    pub fn write(self, bytes: &[u8]) -> io::Result<()> {
        self.write_with(|file| file.write_all(bytes))
    }

    /// Replace the file with whatever `fill` writes.
    pub fn write_with(self, fill: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
        self.publish(fill, |temporary, path| fs::rename(temporary, path))
    }

    /// Publish at the target, or append ` (2)`, ` (3)`, and so on before
    /// the extension if the target already exists.
    /// Existing files are left untouched, even when writers race.
    pub fn write_numbered(self, bytes: &[u8]) -> io::Result<PathBuf> {
        self.prepare(|file| file.write_all(bytes))?
            .install_numbered()
    }

    /// Write and flush a temporary file before publishing it with `install`.
    /// The installer must move the temporary file on success.
    pub fn publish<T>(
        self,
        fill: impl FnOnce(&mut File) -> io::Result<()>,
        install: impl FnOnce(&Path, &Path) -> io::Result<T>,
    ) -> io::Result<T> {
        self.prepare(fill)?.install(install)
    }

    /// Stage the contents for a later commit by the owner of the operation.
    pub fn prepare(
        self,
        fill: impl FnOnce(&mut File) -> io::Result<()>,
    ) -> io::Result<PreparedWrite> {
        let parent = match self.path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };

        fs::create_dir_all(parent)?;

        let (mut output, temporary) = self.create_temporary(parent)?;
        let prepared = PreparedWrite {
            temporary: Some(temporary),
            path: self.path.clone(),
        };

        self.finish(&mut output, fill)?;
        Ok(prepared)
    }

    /// Set final permissions before filling and flushing to disk.
    fn finish(
        &self,
        output: &mut File,
        writer: impl FnOnce(&mut File) -> io::Result<()>,
    ) -> io::Result<()> {
        if self.private {
            use std::os::unix::fs::PermissionsExt;
            output.set_permissions(fs::Permissions::from_mode(0o600))?;
        } else if self.exact {
            use std::os::unix::fs::PermissionsExt;
            output.set_permissions(fs::Permissions::from_mode(self.mode.unwrap_or(0o600)))?;
        } else if let Ok(existing) = self.path.metadata() {
            output.set_permissions(existing.permissions())?;
        }

        writer(output)?;

        if self.sync {
            output.sync_all()?;
        }

        Ok(())
    }

    /// Open a fresh temporary file in `parent`, retrying on name clashes.
    fn create_temporary(&self, parent: &Path) -> io::Result<(File, PathBuf)> {
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        loop {
            let serial = NEXT_TEMPORARY.fetch_add(1, Ordering::Relaxed);
            // Exit tracing cleans up interrupted .trace.tmp-* siblings by name.
            let mut sibling = format!(".{name}.tmp-{}-{serial}", std::process::id());
            if sibling.len() > 255 {
                sibling = format!(".stilra.tmp-{}-{serial}", std::process::id());
            }
            let temporary = parent.join(sibling);
            if temporary.file_name() == self.path.file_name() {
                continue;
            }
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);

            if self.private {
                options.mode(0o600);
            } else if let Some(mode) = self.mode {
                options.mode(mode);
            }

            match options.open(&temporary) {
                Ok(file) => return Ok((file, temporary)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
    }
}

/// A staged file. Drop discards it. Installation consumes it.
///
/// ```no_run
/// # use std::io::Write;
/// let staged = stilra_os::AtomicWrite::private("/tmp/export.png")
///     .prepare(|file| file.write_all(b"contents"))?;
/// let path = staged.install_numbered()?;
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct PreparedWrite {
    temporary: Option<PathBuf>,
    path: PathBuf,
}

impl PreparedWrite {
    fn install<T>(mut self, install: impl FnOnce(&Path, &Path) -> io::Result<T>) -> io::Result<T> {
        let value = install(
            self.temporary.as_deref().expect("pending write"),
            &self.path,
        )?;
        self.temporary = None;

        Ok(value)
    }

    pub fn install_numbered(self) -> io::Result<PathBuf> {
        self.install(|temporary, base| {
            let mut candidate = base.to_owned();

            for number in 2u64.. {
                match stilra_sys::rename::exclusive(temporary, &candidate) {
                    Ok(()) => return Ok(candidate),
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                        let mut name = base
                            .file_stem()
                            .ok_or(io::ErrorKind::InvalidInput)?
                            .to_owned();
                        name.push(format!(" ({number})"));

                        if let Some(extension) = base.extension() {
                            name.push(".");
                            name.push(extension);
                        }

                        candidate.set_file_name(name);
                    }
                    Err(error) => return Err(error),
                }
            }

            unreachable!("the numbers do not run out")
        })
    }
}

impl Drop for PreparedWrite {
    fn drop(&mut self) {
        if let Some(path) = &self.temporary {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

    #[test]
    fn an_exact_mode_ignores_what_a_symlink_points_at() {
        let dir = crate::file_tree::Stage::with_prefix(Path::new("/tmp"), ".atomic-").unwrap();
        let target = dir.path().join("target");
        fs::write(&target, "x").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o777)).unwrap();
        let link = dir.path().join("link");
        symlink(&target, &link).unwrap();
        AtomicWrite::new(&link)
            .exact_mode(0o644)
            .write(b"y")
            .unwrap();
        assert_eq!(fs::metadata(&link).unwrap().mode() & 0o777, 0o644);
        assert_eq!(fs::read_to_string(&target).unwrap(), "x");
        // Without it the replacement would have taken the target's mode.
        let other = dir.path().join("other");
        symlink(&target, &other).unwrap();
        AtomicWrite::new(&other).write(b"z").unwrap();
        assert_eq!(fs::metadata(&other).unwrap().mode() & 0o777, 0o777);
    }

    #[test]
    fn legal_long_configuration_name() {
        let scratch =
            crate::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".long-").unwrap();
        for len in [240, 250, 255] {
            let path = scratch.path().join("a".repeat(len));
            fs::write(&path, b"first").unwrap();
            let staged = AtomicWrite::new(&path).prepare(|_| Ok(())).unwrap();
            AtomicWrite::new(&path).write(b"second").unwrap();
            assert_eq!(fs::read(&path).unwrap(), b"second");
            drop(staged);
            fs::remove_file(path).unwrap();
            assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 0);
        }
    }

    #[test]
    fn interrupted_trace_cleanup_can_identify_temporary_names() {
        let scratch =
            crate::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".trace-").unwrap();
        let path = scratch.path().join("session.trace");
        let stage = AtomicWrite::new(&path).prepare(|_| Ok(())).unwrap();
        let name = stage
            .temporary
            .as_ref()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy();
        assert!(name.starts_with(".session.trace.tmp-"));
    }
}
