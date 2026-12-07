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
/// permissions unless [`private`](Self::private) is used. Data is fsynced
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
    sync: bool,
}

impl AtomicWrite {
    /// Target `path`; new files get the default mode of the process.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            mode: None,
            private: false,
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
        self.publish(
            |file| file.write_all(bytes),
            |temporary, base| {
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

                unreachable!()
            },
        )
    }

    /// Write and flush a temporary file before publishing it with `install`.
    /// The installer must move the temporary file on success.
    pub fn publish<T>(
        self,
        fill: impl FnOnce(&mut File) -> io::Result<()>,
        install: impl FnOnce(&Path, &Path) -> io::Result<T>,
    ) -> io::Result<T> {
        let parent = match self.path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };

        fs::create_dir_all(parent)?;

        let (mut output, temporary) = self.create_temporary(parent)?;
        let result = self
            .finish(&mut output, fill)
            .and_then(|()| install(&temporary, &self.path));

        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }

        result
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
            let temporary = parent.join(format!(".{name}.tmp-{}-{serial}", std::process::id()));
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
