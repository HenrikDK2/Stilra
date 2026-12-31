//! Metadata fingerprint for verifying files across asynchronous operations.

use std::{fs::Metadata, os::unix::fs::MetadataExt};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    identity: (u64, u64),
    size: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl From<&Metadata> for Stamp {
    #[inline]
    fn from(item: &Metadata) -> Self {
        Self {
            identity: (item.dev(), item.ino()),
            size: item.len(),
            modified: (item.mtime(), item.mtime_nsec()),
            changed: (item.ctime(), item.ctime_nsec()),
        }
    }
}

impl Stamp {
    /// Device and inode pair identifying the underlying filesystem object.
    #[inline]
    pub fn identity(self) -> (u64, u64) {
        self.identity
    }

    #[inline]
    pub fn size(self) -> u64 {
        self.size
    }

    #[inline]
    pub fn modified(self) -> (i64, i64) {
        self.modified
    }

    #[inline]
    pub fn changed(self) -> (i64, i64) {
        self.changed
    }

    /// A rename changes ctime. The object and data must still match.
    #[inline]
    pub fn matches_moved(self, now: Self) -> bool {
        now == Self {
            changed: now.changed,
            ..self
        }
    }
}
