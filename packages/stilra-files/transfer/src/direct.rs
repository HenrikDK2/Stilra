//! Direct copies and verified moves; cleanup requires exclusive claims for safe recovery.

use std::{
    fs::{self, File},
    io,
    path::Path,
    sync::atomic::AtomicBool,
};

use super::checkpoint;

mod cleanup;
mod copy;
mod staged;
use copy::{Policy, copy_tree_with, ignore_unsupported};
pub use copy::{copy_tree, validate_target};
pub use staged::{Batch, Settled, move_copy};

#[cfg(test)]
mod tests;

const EINVAL: i32 = 22;
const ENOSYS: i32 = 38;
const EOPNOTSUPP: i32 = 95;

/// Metadata snapshots produced by a completed move (either same-fs rename or copy+retire).
#[derive(Debug)]
pub enum Moved {
    Renamed(fs::Metadata),
    Copied {
        before: fs::Metadata,
        after: fs::Metadata,
    },
}

pub fn is_virtual(source: &Path, destination: &Path) -> bool {
    files_devices::is_either_virtual_fs(source, destination)
}

/// A complete copy was published. Keep its Trash record even if cleanup failed.
#[derive(Debug)]
pub struct Published(pub io::Error, pub std::path::PathBuf);

impl std::fmt::Display for Published {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "{}; recovery data kept at {}",
            self.0,
            self.1.display()
        )
    }
}

impl std::error::Error for Published {}

pub fn move_path(
    source: &Path,
    destination: &Path,
    replace: bool,
    cancel: &AtomicBool,
    advance: &impl Fn(u64),
) -> io::Result<Moved> {
    move_with(
        source,
        destination,
        replace,
        cancel,
        advance,
        Syscalls {
            rename: |source: &Path, destination: &Path, replace| {
                if replace {
                    fs::rename(source, destination)
                } else {
                    stilra_sys::rename::exclusive(source, destination)
                }
            },
            sync_folder: File::sync_all,
        },
    )
}

/// The filesystem calls a move makes, replaceable by tests.
struct Syscalls<R, S> {
    rename: R,
    sync_folder: S,
}

fn move_with(
    source: &Path,
    destination: &Path,
    replace: bool,
    cancel: &AtomicBool,
    advance: &impl Fn(u64),
    syscalls: Syscalls<
        impl FnOnce(&Path, &Path, bool) -> io::Result<()>,
        impl FnOnce(&File) -> io::Result<()>,
    >,
) -> io::Result<Moved> {
    let Syscalls {
        rename,
        sync_folder,
    } = syscalls;
    checkpoint(cancel)?;
    let original = source.symlink_metadata()?;
    validate_target(source, destination, &original, replace)?;

    match rename(source, destination, replace) {
        Ok(()) => Ok(Moved::Renamed(original)),
        Err(error) if can_copy_instead(&error, replace) => {
            // Some FUSE backends cannot do RENAME_NOREPLACE. Copying with exclusive
            // creation is safe; a check followed by plain rename would overwrite races.
            let folder = File::open(destination.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
            let copies = copy_tree_with(
                source,
                destination,
                replace,
                cancel,
                advance,
                Policy::direct_move(),
            )?;
            let retire = || {
                let moved = destination.symlink_metadata()?;
                // The files are flushed, but their names are not until the folder is. A backend
                // that cannot flush folders gives no stronger promise to wait for.
                ignore_unsupported(sync_folder(&folder))?;
                cleanup::retire(&copies, &original)?;
                Ok(Moved::Copied {
                    before: original,
                    after: moved,
                })
            };
            retire().map_err(|error| io::Error::other(Published(error, destination.into())))
        }
        Err(error) => Err(error),
    }
}

fn can_copy_instead(error: &io::Error, replace: bool) -> bool {
    error.kind() == io::ErrorKind::CrossesDevices
        || is_unsupported(error)
        || (replace
            && matches!(
                error.kind(),
                io::ErrorKind::AlreadyExists
                    | io::ErrorKind::IsADirectory
                    | io::ErrorKind::NotADirectory
                    | io::ErrorKind::DirectoryNotEmpty
            ))
}

fn is_unsupported(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::Unsupported | io::ErrorKind::InvalidInput
    ) || matches!(error.raw_os_error(), Some(EINVAL | ENOSYS | EOPNOTSUPP))
}
