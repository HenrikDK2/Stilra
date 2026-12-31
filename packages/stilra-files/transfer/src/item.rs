//! One entry of a job.

use std::path::PathBuf;

use crate::trash;

pub struct Item {
    pub source: PathBuf,
    pub destination: Option<PathBuf>,
    pub finishing_merge: bool,
    pub removal: Option<Box<trash::Removal>>,
    /// Not in a batch: moved by itself, with its own flushes.
    pub alone: bool,
}

impl Item {
    pub fn new(source: PathBuf, destination: Option<PathBuf>) -> Self {
        Self {
            source,
            destination,
            finishing_merge: false,
            removal: None,
            alone: false,
        }
    }
}
