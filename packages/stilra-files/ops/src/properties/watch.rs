use std::{
    collections::{HashMap, HashSet},
    os::fd::{AsFd, BorrowedFd},
    path::Path,
    sync::{Arc, Mutex},
};

use stilra_sys::inotify::{DirectoryWatch, WatchId};

/// Properties watches are independent of navigation and shared between overlapping scans.
pub struct PropertyWatch {
    pub source: DirectoryWatch,
    references: Mutex<HashMap<WatchId, usize>>,
}

impl PropertyWatch {
    pub fn new() -> std::io::Result<Arc<Self>> {
        Ok(Arc::new(Self {
            source: DirectoryWatch::with_attributes(&[])?,
            references: Mutex::default(),
        }))
    }

    pub fn changed(&self) -> std::io::Result<bool> {
        let references = self
            .references
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut changed = false;
        self.source.drain(|event| {
            changed |=
                event.overflow() || event.watch.is_some_and(|id| references.contains_key(&id));
        })?;

        Ok(changed)
    }
}

impl AsFd for PropertyWatch {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.source.as_fd()
    }
}

pub struct PropertyLease {
    source: Arc<PropertyWatch>,
    watched: HashSet<WatchId>,
}

impl PropertyLease {
    pub(super) fn new(source: Arc<PropertyWatch>) -> Self {
        Self {
            source,
            watched: HashSet::new(),
        }
    }

    pub(super) fn add(&mut self, path: &Path) {
        const MAX_DIRECTORIES: usize = 1024;

        if self.watched.len() >= MAX_DIRECTORIES {
            return;
        }

        let mut references = self
            .source
            .references
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        if let Ok(id) = self.source.source.add(path)
            && self.watched.insert(id)
        {
            *references.entry(id).or_default() += 1;
        }
    }
}

impl Drop for PropertyLease {
    fn drop(&mut self) {
        let mut references = self
            .source
            .references
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        for id in self.watched.drain() {
            if let Some(count) = references.get_mut(&id) {
                *count -= 1;

                if *count == 0 {
                    references.remove(&id);
                    if let Err(err) = self.source.source.remove(id) {
                        stilra_log::debug!(
                            "files-properties",
                            error = err,
                            "failed to remove property watch"
                        );
                    }
                }
            }
        }
    }
}
