//! One entry of a job.

use std::path::PathBuf;

use super::trash;

pub(crate) struct Item {
    pub(crate) source: PathBuf,
    pub(crate) destination: Option<PathBuf>,
    pub(super) finishing_merge: bool,
    pub(super) removal: Option<Box<trash::Removal>>,
    /// Not in a batch: moved by itself, with its own flushes.
    pub(super) alone: bool,
}

impl Item {
    pub(crate) fn new(source: PathBuf, destination: Option<PathBuf>) -> Self {
        Self {
            source,
            destination,
            finishing_merge: false,
            removal: None,
            alone: false,
        }
    }
}
