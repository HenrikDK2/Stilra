//! Small files moved to one folder on another disk share their flushes.
//!
//! The order is that of a single move, for the whole batch at once: copy every file into its
//! hidden stage, flush the filesystem, publish the names, flush the folder, and only then
//! delete sources. Until then every source is untouched, so a batch can be dropped at any
//! moment before its names are published.

use std::{fs, os::unix::fs::MetadataExt, path::PathBuf};

use super::*;

/// Files and bytes one flush covers. Bounds what a cancelled move copies in vain and how long
/// finished files stay hidden.
const MAX_FILES: usize = 64;
const MAX_BYTES: u64 = 64 << 20;
/// Larger files gain nothing from sharing a flush and pace their own writes.
const MAX_FILE: u64 = 8 << 20;

struct Staged {
    source: PathBuf,
    destination: PathBuf,
    stage: Stage,
    copies: Vec<cleanup::Copy>,
    original: Metadata,
}

/// Copies waiting for their shared flush.
pub struct Batch<S: Steps = Native> {
    steps: S,
    parent: PathBuf,
    folder: File,
    filesystem: S::Filesystem,
    files: Vec<Staged>,
    bytes: u64,
}

/// A source with its destination.
pub type Pair = (PathBuf, PathBuf);

/// What became of a batch, in the order its files were added.
#[derive(Default)]
pub struct Settled {
    pub moved: Vec<(Pair, Moved)>,
    /// Not published, sources untouched: move them one by one.
    pub returned: Vec<Pair>,
    /// Published, but a source is still there.
    pub failed: Vec<(Pair, io::Error)>,
}

impl Batch {
    /// A batch for `destination`'s folder, when moving `source` there may share flushes.
    pub fn open(source: &Path, destination: &Path) -> Option<Self> {
        let parent = destination.parent()?;
        let device = parent.metadata().ok()?.dev();

        if !fits(source, device) || files_devices::removable(device) {
            return None;
        }

        Self::open_with(Native, parent)
    }
}

/// A plain file on another device, in a folder it can be deleted from.
fn fits(source: &Path, device: u64) -> bool {
    source.symlink_metadata().is_ok_and(|file| {
        // Deleting one of several links would change the others.
        file.is_file() && file.nlink() == 1 && file.len() <= MAX_FILE && file.dev() != device
    }) && source.parent().is_some_and(stilra_sys::fs::deletable_from)
}

impl<S: Steps> Batch<S> {
    fn open_with(steps: S, parent: &Path) -> Option<Self> {
        Some(Self {
            folder: steps.open_folder(parent).ok()?,
            filesystem: steps.open(parent).ok()??,
            steps,
            parent: parent.into(),
            files: Vec::new(),
            bytes: 0,
        })
    }

    /// Whether this move can join. A name that exists needs an answer first, and so does one
    /// that an earlier file of the batch is about to take.
    pub fn accepts(&self, source: &Path, destination: &Path) -> bool {
        destination.parent() == Some(self.parent.as_path())
            && self
                .folder
                .metadata()
                .is_ok_and(|folder| fits(source, folder.dev()))
            && self
                .files
                .iter()
                .all(|file| file.destination != destination)
            && matches!(
                destination.symlink_metadata(),
                Err(error) if error.kind() == io::ErrorKind::NotFound
            )
    }

    pub fn is_full(&self) -> bool {
        self.files.len() >= MAX_FILES || self.bytes >= MAX_BYTES
    }

    /// Copies one file into its stage. Nothing is visible yet; an error leaves no trace.
    pub fn add(
        &mut self,
        source: &Path,
        destination: &Path,
        cancel: &AtomicBool,
        advance: &impl Fn(u64),
    ) -> io::Result<()> {
        checkpoint(cancel)?;
        let original = source.symlink_metadata()?;
        let stage = Stage::beside(destination)?;
        let payload = stage.path().join("payload");
        let policy = Policy::native(CopyOptions::default());
        let copies = match copy_tree_with(source, &payload, false, cancel, advance, policy) {
            Ok(copies) => copies,
            Err(error) => return Err(keep_incomplete(error, stage)),
        };

        self.bytes += original.len();
        self.files.push(Staged {
            source: source.into(),
            destination: destination.into(),
            stage,
            copies,
            original,
        });
        Ok(())
    }

    /// Makes the copies durable, publishes them, and deletes the sources of those that are.
    pub fn settle(mut self, cancel: &AtomicBool) -> io::Result<Settled> {
        let mut settled = Settled::default();
        let mut files = std::mem::take(&mut self.files);

        // The filesystem names no file for a failed write, so each is copied and flushed anew.
        let flushed = self.steps.sync_copy(&self.filesystem);
        checkpoint(cancel)?;
        let mut published = Vec::with_capacity(files.len());

        for file in files.drain(..) {
            let payload = file.stage.path().join("payload");
            let entry = match &flushed {
                Ok(()) => fs::symlink_metadata(&payload).and_then(|moved| {
                    self.steps.publish(&payload, &file.destination)?;
                    Ok(Moved::Copied {
                        before: file.original.clone(),
                        after: moved,
                    })
                }),
                Err(error) => Err(error.kind().into()),
            };

            match entry {
                Ok(entry) => published.push((file, entry)),
                // Often a name someone else took meanwhile: the single move asks about it.
                Err(_) => settled.returned.push((file.source, file.destination)),
            }
        }

        if published.is_empty() {
            return Ok(settled);
        }

        // Without this a power cut could undo a rename after its source is gone.
        let named = self.steps.sync_folder(&self.folder);

        for (mut file, entry) in published {
            let payload = file.stage.path().join("payload");
            let retired = match &named {
                Ok(()) => file
                    .copies
                    .iter_mut()
                    .try_for_each(|copy| copy.published_at(&payload, &file.destination))
                    .and_then(|()| self.steps.retire(&file.copies, &file.original)),
                Err(error) => Err(io::Error::new(error.kind(), error.to_string())),
            };
            let pair = (file.source, file.destination);

            match retired {
                Ok(()) => settled.moved.push((pair, entry)),
                Err(error) => {
                    let error = io::Error::other(Published(error, pair.1.clone()));
                    settled.failed.push((pair, error));
                }
            }
        }

        Ok(settled)
    }
}

#[cfg(test)]
mod tests;
