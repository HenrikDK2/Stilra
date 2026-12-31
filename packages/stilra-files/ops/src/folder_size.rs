//! Fast parallel recursive folder measurement, shared worker pool, and disk cache codec.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

mod cache;
mod job;
mod open;
mod pool;
mod sync;
mod walk;

#[cfg(test)]
mod tests;

pub use cache::{CachedFolders, load_cache, save_cache};
pub use pool::FolderSizePool;

/// Request to measure one folder asynchronously on the shared [`FolderSizePool`].
pub struct FolderSizeRequest {
    pub generation: u64,
    pub id: u32,
    pub path: PathBuf,
    pub stop: Arc<AtomicBool>,
}

/// Completion from [`FolderSizePool`], including root modification time and memoized subtrees.
pub struct FolderSizeReply {
    pub generation: u64,
    pub id: u32,
    pub bytes: Option<u64>,
    pub modified: Option<i64>,
    pub subtrees: Vec<(PathBuf, u64, Option<i64>)>,
}

/// Returns the recursive logical bytes of the folder at `path`, or `None` if `path`
/// cannot be opened as a directory or `stop` is set. Symbolic links are never followed
/// (they count their own length), mounts on other filesystems are skipped, hardlinks are
/// counted once, and unreadable nested subfolders are skipped without failing the scan.
///
/// ```text
/// use std::sync::atomic::AtomicBool;
///
/// let root = std::env::temp_dir().join(format!("folder-size-doc-{}", std::process::id()));
/// std::fs::create_dir_all(root.join("inner")).unwrap();
/// std::fs::write(root.join("inner/file"), [0; 10]).unwrap();
/// assert_eq!(files_ops::folder_size::measure(&root, &AtomicBool::new(false)), Some(10));
/// std::fs::remove_dir_all(root).unwrap();
/// ```
pub fn measure(path: &Path, stop: &AtomicBool) -> Option<u64> {
    sync::measure_sync(path, stop)
}
