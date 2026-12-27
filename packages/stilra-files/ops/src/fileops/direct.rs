//! Direct copies and verified moves; cleanup requires exclusive claims for safe recovery.

use std::{
    fs::{self, File},
    io,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

use stilra_os_files::file_tree;

use super::{
    Kind, Progress,
    transfer::checkpoint,
    trash,
    undo::{Change, Copied, Entry},
};

mod cleanup;
mod copy;
mod staged;
use copy::{Policy, copy_tree, copy_tree_with, ignore_unsupported, validate_target};
pub(super) use staged::{Batch, Settled, move_copy};

#[cfg(test)]
mod tests;

const EINVAL: i32 = 22;
const ENOSYS: i32 = 38;
const EOPNOTSUPP: i32 = 95;

pub(super) fn is_virtual(source: &Path, destination: &Path) -> bool {
    crate::devices::is_either_virtual_fs(source, destination)
}

pub(super) fn publish(
    kind: Kind,
    source: &Path,
    destination: &Path,
    progress: &Progress,
) -> io::Result<Vec<Change>> {
    let advance = |bytes| {
        progress.bytes.fetch_add(bytes, Ordering::Relaxed);
    };

    match kind {
        Kind::Copy => {
            copy_tree(source, destination, false, &progress.cancel, &advance)?;
            Ok(vec![Change::Copy(Copied::new(destination, destination)?)])
        }
        Kind::Move | Kind::Rename => {
            let moved = move_path(source, destination, false, &progress.cancel, &advance)?;
            Ok(vec![Change::Move(source.into(), destination.into(), moved)])
        }
        Kind::Extract => {
            copy_tree(source, destination, false, &progress.cancel, &|_| {})?;
            let copied = Copied::new(destination, destination)?;
            file_tree::remove(source)?;
            Ok(vec![Change::Copy(copied)])
        }
        _ => unreachable!("only transfers have a destination"),
    }
}

pub(super) fn replace(
    kind: Kind,
    source: &Path,
    destination: &Path,
    progress: &Progress,
) -> io::Result<Vec<Change>> {
    // Never destroy an existing item on a device that cannot keep a Trash backup.
    if crate::devices::is_virtual_fs(destination) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Replace is not reversible on this device; keep both items instead",
        ));
    }

    replace_native(kind, source, destination, progress)
}

fn replace_native(
    kind: Kind,
    source: &Path,
    destination: &Path,
    progress: &Progress,
) -> io::Result<Vec<Change>> {
    checkpoint(&progress.cancel)?;
    validate_target(source, destination, &source.symlink_metadata()?, true)?;
    let backup = trash::put(destination, &progress.cancel)?;

    match publish(kind, source, destination, progress) {
        Ok(mut changes) => {
            changes.insert(0, Change::Trash(backup));
            Ok(changes)
        }
        Err(error) => match backup.apply(false, &AtomicBool::new(false)) {
            Ok(()) => Err(error),
            Err(restore) => Err(io::Error::other(format!(
                "{error}; restoring the original also failed: {restore}"
            ))),
        },
    }
}

/// A complete copy was published. Keep its Trash record even if cleanup failed.
#[derive(Debug)]
pub(super) struct Published(io::Error, std::path::PathBuf);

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

pub(super) fn move_path(
    source: &Path,
    destination: &Path,
    replace: bool,
    cancel: &AtomicBool,
    advance: &impl Fn(u64),
) -> io::Result<Entry> {
    move_with(
        source,
        destination,
        replace,
        cancel,
        advance,
        (
            |source: &Path, destination: &Path, replace| {
                if replace {
                    fs::rename(source, destination)
                } else {
                    stilra_sys::rename::exclusive(source, destination)
                }
            },
            File::sync_all,
        ),
    )
}

fn move_with(
    source: &Path,
    destination: &Path,
    replace: bool,
    cancel: &AtomicBool,
    advance: &impl Fn(u64),
    (rename, sync_folder): (
        impl FnOnce(&Path, &Path, bool) -> io::Result<()>,
        impl FnOnce(&File) -> io::Result<()>,
    ),
) -> io::Result<Entry> {
    checkpoint(cancel)?;
    let original = source.symlink_metadata()?;
    validate_target(source, destination, &original, replace)?;

    match rename(source, destination, replace) {
        Ok(()) => Ok(Entry::from_meta(&original)),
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
                Ok(Entry::moved(&original, &moved))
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
