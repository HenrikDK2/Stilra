//! A shared folder never goes away with its share still in place: a new
//! folder of the same name would be open to the same people. Sharing ends
//! right before the step that takes the folder away, and the folder stays if
//! it can't. A folder that only moves loses its share afterwards.
use std::{
    io,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

use super::{Job, trash, undo::Change};

use crate::devices::sharing::folders::{self, Folder, Keeper};

/// Who knows and ends the shares. Tests use a stand-in.
pub(super) trait Registry: Send {
    fn folders(&mut self) -> io::Result<Vec<Folder>>;
    /// End everything in `shared`, all at or below `path`.
    fn withdraw(&mut self, path: &Path, shared: &[Folder]) -> io::Result<()>;
    /// End what is no longer there of `moved`.
    fn prune(&mut self, moved: &[Folder]) -> io::Result<()>;
}

struct Installed;

impl Registry for Installed {
    fn folders(&mut self) -> io::Result<Vec<Folder>> {
        folders::listed()
    }

    fn withdraw(&mut self, path: &Path, shared: &[Folder]) -> io::Result<()> {
        folders::withdraw(path, shared)
    }

    fn prune(&mut self, moved: &[Folder]) -> io::Result<()> {
        folders::prune(moved)
    }
}

/// What one job did to sharing.
pub(super) struct Sharing {
    registry: Box<dyn Registry>,
    ended: Vec<Folder>,
    /// Shares of removed folders that only the system configuration can end.
    kept: Vec<Folder>,
    moved: Vec<Folder>,
    /// Ending the shares here failed halfway, so they may no longer be
    /// listed. The next try must still finish.
    unfinished: Option<PathBuf>,
    /// Said with an error: a folder that stayed, but without its share.
    left: Option<String>,
}

impl Default for Sharing {
    fn default() -> Self {
        Self::with(Box::new(Installed))
    }
}

impl Sharing {
    pub fn with(registry: Box<dyn Registry>) -> Self {
        Self {
            registry,
            ended: Vec::new(),
            kept: Vec::new(),
            moved: Vec::new(),
            unfinished: None,
            left: None,
        }
    }

    /// Call before `path` is trashed, deleted or replaced. `verify` runs only
    /// for a shared folder and may still refuse, before its sharing ends.
    /// Returns whether sharing ended, so the folder had better go now.
    pub fn before_removing(
        &mut self,
        path: &Path,
        verify: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<bool> {
        let Some((real, shared)) = self.shared_in(path)? else {
            return Ok(false);
        };
        let (kept, ending): (Vec<_>, Vec<_>) =
            shared.into_iter().partition(|f| f.keeper == Keeper::System);
        let retry = self.unfinished.as_ref() == Some(&real);
        let ends = !ending.is_empty() || retry;
        if ends {
            verify()?;
            self.unfinished = Some(real.clone());
            self.registry.withdraw(&real, &ending).map_err(|error| {
                io::Error::other(format!("Sharing couldn’t be stopped. {error}"))
            })?;
            self.unfinished = None;
            self.ended.extend(ending);
        }
        self.kept.extend(kept);
        Ok(ends)
    }

    /// Call before `path` gets another name or place.
    pub fn before_moving(&mut self, path: &Path) -> io::Result<()> {
        if let Some((_, shared)) = self.shared_in(path)? {
            self.moved.extend(shared);
        }
        Ok(())
    }

    /// The shares at `path` and below it, and `path` with its parent
    /// resolved. A link is not the folder it leads to.
    fn shared_in(&mut self, path: &Path) -> io::Result<Option<(PathBuf, Vec<Folder>)>> {
        let folders = self.registry.folders();
        if folders.as_ref().is_ok_and(Vec::is_empty) && self.unfinished.is_none() {
            return Ok(None);
        }
        if !path.symlink_metadata().is_ok_and(|meta| meta.is_dir()) {
            return Ok(None);
        }
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return Ok(None);
        };
        let real = parent.canonicalize()?.join(name);
        let shared = folders?.into_iter().filter(|f| f.is_in(&real)).collect();
        Ok(Some((real, shared)))
    }

    /// End the shares whose folder moved, once the job is over.
    pub fn finish(&mut self) {
        let moved = std::mem::take(&mut self.moved);
        if moved.is_empty() {
            return;
        }
        let left = self
            .registry
            .prune(&moved)
            .and_then(|()| self.registry.folders());
        match left {
            Ok(left) => self
                .ended
                .extend(moved.into_iter().filter(|f| !left.contains(f))),
            // The connection check refuses them, and the next look at the
            // shares tries again.
            Err(error) => {
                stilra_log::warn!(
                    "action",
                    "ending the shares of moved folders failed: {error}"
                )
            }
        }
    }

    /// The job stopped at an error: note which folders stayed unshared.
    pub fn stopped(&mut self) {
        let left = self
            .ended
            .iter()
            .filter(|f| f.keeper != Keeper::Invitation && f.path.is_dir());
        let names: Vec<_> = left.map(|f| f.name.as_str()).collect();
        self.left = match names.as_slice() {
            [] => None,
            [name] => Some(format!("“{name}” is no longer shared.")),
            many => Some(format!("{} folders are no longer shared.", many.len())),
        };
    }

    pub fn left_unshared(&self) -> Option<&str> {
        self.left.as_deref()
    }

    pub fn changed(&self) -> bool {
        !self.ended.is_empty()
    }

    pub fn summary(&self) -> Option<String> {
        folders::summary(&self.ended, &self.kept)
    }
}

impl Job {
    /// Whether a shared folder lost its share.
    pub fn ended_sharing(&self) -> bool {
        self.sharing.changed()
    }

    /// What to add to an error: the folder is still there, but unshared.
    pub fn left_unshared(&self) -> Option<&str> {
        self.sharing.left_unshared()
    }

    /// One line about the shares that ended or stay behind.
    pub fn sharing_summary(&self) -> Option<String> {
        self.sharing.summary()
    }

    pub(super) fn trash(&mut self, source: &Path) -> io::Result<()> {
        let unshared = self.sharing.before_removing(source, || Ok(()))?;
        // Cancelling between the two would leave the folder unshared.
        let never = AtomicBool::new(false);
        let cancel = if unshared {
            &never
        } else {
            &self.progress.cancel
        };
        let stored = trash::put_cached(source, cancel, &mut self.cache)?;
        self.changes.push(Change::Trash(stored));
        Ok(())
    }
}

#[cfg(test)]
pub(super) mod tests;
