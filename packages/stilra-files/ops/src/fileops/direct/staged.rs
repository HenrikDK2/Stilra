//! Publish native cross-device moves atomically, then retire only verified entries.

use std::{
    fs::{File, Metadata},
    io,
    os::unix::fs::MetadataExt,
    path::Path,
    sync::atomic::AtomicBool,
};
use stilra_os::file_tree::{CopyOptions, Stage};
use stilra_sys::{fs::FilesystemFlush, rename::exclusive};

use super::{
    Entry, Published, checkpoint, cleanup,
    copy::{IncompleteRollback, Policy, copy_tree_with},
};

/// The steps after the copy whose order keeps one durable copy at every moment. Separate, so
/// tests can record the order and fail each step.
trait Steps {
    type Filesystem;

    /// Comes before the copy, because `sync_copy` fails only for write errors after it.
    /// None when the copy must flush file by file.
    fn open(&self, stage: &Path) -> io::Result<Option<Self::Filesystem>>;

    fn sync_copy(&self, filesystem: &Self::Filesystem) -> io::Result<()>;

    fn publish(&self, payload: &Path, destination: &Path) -> io::Result<()> {
        exclusive(payload, destination)
    }

    fn sync_folder(&self, folder: &File) -> io::Result<()> {
        folder.sync_all()
    }

    fn retire(&self, copies: &[cleanup::Copy], original: &Metadata) -> io::Result<()> {
        cleanup::retire(copies, original)
    }
}

struct Native;

impl Steps for Native {
    type Filesystem = FilesystemFlush;

    fn open(&self, stage: &Path) -> io::Result<Option<FilesystemFlush>> {
        FilesystemFlush::open(stage)
    }

    fn sync_copy(&self, filesystem: &FilesystemFlush) -> io::Result<()> {
        filesystem.flush()
    }
}

pub(in crate::fileops) fn move_copy(
    source: &Path,
    destination: &Path,
    cancel: &AtomicBool,
    advance: &impl Fn(u64),
) -> io::Result<Entry> {
    move_with(source, destination, cancel, &Native, |payload, policy| {
        copy_tree_with(source, payload, false, cancel, advance, policy)
    })
}

fn move_with(
    source: &Path,
    destination: &Path,
    cancel: &AtomicBool,
    steps: &impl Steps,
    copy: impl FnOnce(&Path, Policy) -> io::Result<Vec<cleanup::Copy>>,
) -> io::Result<Entry> {
    let original = source.symlink_metadata()?;
    // Opened before the copy: a folder that cannot be flushed must not cost the source.
    let folder = File::open(destination.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let stage = Stage::beside(destination)?;
    let payload = stage.path().join("payload");
    // One flush covers a whole tree. A single file, a removable drive and a filesystem that
    // leaves data in the drive's cache are flushed file by file while copying.
    let filesystem = if original.is_dir() && !crate::devices::removable(folder.metadata()?.dev()) {
        steps.open(stage.path())?
    } else {
        None
    };
    let options = if filesystem.is_some() {
        CopyOptions::default()
    } else {
        CopyOptions::default().removable()
    };
    let mut copies = match copy(&payload, Policy::native(options)) {
        Ok(copies) => copies,
        Err(mut error) => {
            if let Some(incomplete) = error
                .get_mut()
                .and_then(|inner| inner.downcast_mut::<IncompleteRollback>())
            {
                incomplete.recovery_at(stage.preserve());
            }
            return Err(error);
        }
    };

    if let Some(filesystem) = &filesystem {
        steps.sync_copy(filesystem)?;
        checkpoint(cancel)?;
    }

    let moved = payload.symlink_metadata()?;
    steps.publish(&payload, destination)?;

    let mut retire = || {
        for copy in &mut copies {
            copy.published_at(&payload, destination)?;
        }
        // Without this a power cut could undo the rename after the source is gone.
        steps.sync_folder(&folder)?;
        steps.retire(&copies, &original)
    };
    retire()
        .map(|()| Entry::moved(&original, &moved))
        .map_err(|error| io::Error::other(Published(error, destination.into())))
}

#[cfg(test)]
mod tests;
