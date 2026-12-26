//! A persistent lock inode, with ownership released by the kernel on exit.

use crate::common::Result;
use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::Path;

pub struct Lease {
    _file: File,
}

impl Lease {
    pub fn attempt(path: &Path) -> io::Result<Option<Self>> {
        if let Some(directory) = path.parent() {
            std::fs::create_dir_all(directory)?;
        }

        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self { _file: file })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }

    pub fn acquire(path: &Path) -> Result<Self> {
        Self::attempt(path)
            .map_err(|error| format!("{}: {error}", path.display()))?
            .ok_or_else(|| {
                format!(
                    "another benchmark owns {}; retry when it finishes",
                    path.display()
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture_io::Scratch;

    #[test]
    fn concurrent_owners_require_distinct_lanes_and_stale_lock_files_are_reusable() {
        let scratch = Scratch::new("bench-lease-").unwrap();
        let same = scratch.path().join("one");
        std::fs::write(&same, "old pid record").unwrap();
        let owner = Lease::acquire(&same).unwrap();
        assert!(Lease::attempt(&same).unwrap().is_none());
        let other = Lease::acquire(&scratch.path().join("two")).unwrap();
        drop(owner);
        assert!(same.exists());
        assert!(Lease::acquire(&same).is_ok());
        drop(other);
    }
}
