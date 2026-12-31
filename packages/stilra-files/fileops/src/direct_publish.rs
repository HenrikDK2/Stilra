//! High-level direct publish and reversible replace helpers combining `files-transfer::direct`,
//! `trash`, and `undo`.

use std::{
    io,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

use files_transfer::{Progress, checkpoint, direct};
use stilra_os_files::file_tree;

use crate::{
    Kind, trash,
    undo::{Change, Copied, Entry},
};

pub(crate) fn publish(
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
            direct::copy_tree(source, destination, false, &progress.cancel, &advance)?;
            Ok(vec![Change::Copy(Copied::new(destination, destination)?)])
        }
        Kind::Move | Kind::Rename => {
            let moved = direct::move_path(source, destination, false, &progress.cancel, &advance)?;
            Ok(vec![Change::Move(
                source.into(),
                destination.into(),
                Entry::from_moved(moved),
            )])
        }
        Kind::Extract => {
            direct::copy_tree(source, destination, false, &progress.cancel, &|_| {})?;
            let copied = Copied::new(destination, destination)?;
            file_tree::remove(source)?;
            Ok(vec![Change::Copy(copied)])
        }
        _ => unreachable!("only transfers have a destination"),
    }
}

pub(crate) fn replace(
    kind: Kind,
    source: &Path,
    destination: &Path,
    progress: &Progress,
) -> io::Result<Vec<Change>> {
    // Never destroy an existing item on a device that cannot keep a Trash backup.
    if files_devices::is_virtual_fs(destination) {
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
    direct::validate_target(source, destination, &source.symlink_metadata()?, true)?;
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
