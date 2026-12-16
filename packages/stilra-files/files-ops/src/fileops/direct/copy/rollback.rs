//! Identify retained partial copies so outer staging owners preserve them.

use std::{
    fmt, io,
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub(in crate::fileops::direct) struct IncompleteRollback {
    error: io::Error,
    cleanup: io::Error,
    entry: PathBuf,
    recovery: PathBuf,
}

impl IncompleteRollback {
    pub(super) fn new(error: io::Error, cleanup: io::Error, entry: &Path, root: &Path) -> Self {
        Self {
            error,
            cleanup,
            entry: entry.into(),
            recovery: root.into(),
        }
    }

    pub(in crate::fileops::direct) fn recovery_at(&mut self, path: PathBuf) {
        self.recovery = path;
    }
}

impl fmt::Display for IncompleteRollback {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            out,
            "{}; partial copy cleanup failed: {}: {}; inspect {} for remaining partial data",
            self.error,
            self.entry.display(),
            self.cleanup,
            self.recovery.display()
        )
    }
}

impl std::error::Error for IncompleteRollback {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cleanup)
    }
}
