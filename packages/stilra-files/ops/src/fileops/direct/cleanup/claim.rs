//! Claim one entry before cleanup, without taking recursive ownership of its contents.

use std::{
    ffi::OsString,
    fs::{self, File, Metadata},
    io,
    os::{
        fd::{AsFd, AsRawFd},
        unix::fs::MetadataExt,
    },
    path::{Path, PathBuf},
};

use crate::fileops::Stamp;

pub(in crate::fileops::direct) fn remove(
    path: &Path,
    before: &Metadata,
    verify: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    Claim::take(path, stilra_sys::rename::exclusive)?.remove(before, verify)
}

// No recursive Drop: a rejected claim may contain another writer's data.
struct Claim {
    parent: File,
    directory: File,
    original: PathBuf,
    name: OsString,
    storage: OsString,
}

impl Claim {
    fn take(
        source: &Path,
        rename: impl FnOnce(&Path, &Path) -> io::Result<()>,
    ) -> io::Result<Self> {
        let parent_path = source.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let parent_path = if parent_path.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent_path
        };
        let name = source.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        let parent = stilra_sys::fs::open_directory(parent_path)?;
        let (directory, storage) = private_directory(&parent, parent_path)?;
        let claim = Self {
            parent,
            directory,
            original: source.into(),
            name: name.into(),
            storage,
        };

        if let Err(error) = rename(&claim.source(), &claim.held()) {
            return Err(claim.finish_error(error));
        }

        Ok(claim)
    }

    fn source(&self) -> PathBuf {
        anchored(&self.parent).join(&self.name)
    }

    fn held(&self) -> PathBuf {
        anchored(&self.directory).join("entry")
    }

    fn recovery(&self) -> PathBuf {
        fs::read_link(anchored(&self.directory)).unwrap_or_else(|_| {
            self.original
                .parent()
                .unwrap_or(Path::new("."))
                .join(&self.storage)
        })
    }

    fn remove(self, before: &Metadata, verify: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        let removed = self.validate(before).and_then(|claimed| {
            verify()?;

            // The rename allowance ends here; later metadata changes reject cleanup.
            if Stamp::from(&self.held().symlink_metadata()?) != Stamp::from(&claimed) {
                return Err(io::Error::other("Claimed entry changed during cleanup"));
            }

            if claimed.is_dir() {
                // A child added after verification must keep the directory alive.
                fs::remove_dir(self.held())
            } else {
                fs::remove_file(self.held())
            }
        });

        match removed {
            Ok(()) => self.finish(),
            Err(error) => Err(self.restore(error)),
        }
    }

    fn validate(&self, before: &Metadata) -> io::Result<Metadata> {
        let claimed = self.held().symlink_metadata()?;
        let current = Stamp::from(&claimed);
        let renamed = Stamp {
            changed: current.changed,
            ..Stamp::from(before)
        };

        if current != renamed
            || claimed.mode() != before.mode()
            || claimed.uid() != before.uid()
            || claimed.gid() != before.gid()
            || claimed.nlink() != before.nlink()
        {
            return Err(io::Error::other("Entry changed before cleanup claim"));
        }

        Ok(claimed)
    }

    fn restore(self, error: io::Error) -> io::Error {
        if let Err(restore) = stilra_sys::rename::exclusive(&self.held(), &self.source()) {
            return io::Error::other(format!(
                "{error}; could not restore {}: {restore}; recovery data kept at {}",
                self.original.display(),
                self.recovery().join("entry").display()
            ));
        }

        self.finish_error(error)
    }

    fn finish_error(self, error: io::Error) -> io::Error {
        match self.finish() {
            Ok(()) => error,
            Err(cleanup) => io::Error::new(error.kind(), format!("{error}; {cleanup}")),
        }
    }

    fn finish(self) -> io::Result<()> {
        let path = anchored(&self.parent).join(&self.storage);
        let cleanup = (|| {
            let current = path.symlink_metadata()?;
            let owned = self.directory.metadata()?;

            if (current.dev(), current.ino()) != (owned.dev(), owned.ino()) {
                return Err(io::Error::other("Recovery directory was replaced"));
            }

            fs::remove_dir(path)
        })();

        cleanup.map_err(|error| {
            io::Error::new(
                error.kind(),
                format!(
                    "{error}; recovery directory kept at {}",
                    self.recovery().display()
                ),
            )
        })
    }
}

fn anchored(directory: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", directory.as_raw_fd()))
}

fn private_directory(parent: &File, display: &Path) -> io::Result<(File, OsString)> {
    loop {
        // perf-ok: retried only on a name collision; the returned name must be owned.
        let name = OsString::from(format!(".files-retire-{}", stilra_os_api::random::hex(12)?));
        let path = anchored(parent).join(&name);

        match stilra_sys::fs::create_directory_at(parent.as_fd(), Path::new(&name), 0o700) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }

        let opened = stilra_sys::fs::open_directory(&path).and_then(|directory| {
            if directory.metadata()?.mode() & 0o077 != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "Recovery directory is not private",
                ));
            }

            Ok(directory)
        });

        return match opened {
            Ok(directory) => Ok((directory, name)),
            Err(error) => match fs::remove_dir(path) {
                Ok(()) => Err(error),
                Err(cleanup) => Err(io::Error::new(
                    error.kind(),
                    format!(
                        "{error}; {cleanup}; recovery directory kept at {}",
                        display.join(name).display()
                    ),
                )),
            },
        };
    }
}

#[cfg(test)]
mod tests;
