//! Parallel recursive folder measurement for the Details Size column.

use std::{
    collections::HashSet,
    fs, io,
    num::NonZeroUsize,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
};

/// Most walker threads used for one folder.
const MAX_WORKERS: usize = 4;

#[derive(Default)]
struct Queue {
    folders: Vec<PathBuf>,
    /// Folders popped but not yet fully read.
    busy: usize,
    failed: bool,
}

struct Walk<'a> {
    queue: Mutex<Queue>,
    ready: Condvar,
    seen_inodes: Mutex<HashSet<(u64, u64)>>,
    bytes: AtomicU64,
    device: u64,
    stop: &'a AtomicBool,
}

/// Returns the recursive logical bytes of the folder at `path`, or `None` after an
/// error or once `stop` is set. Symbolic links are never followed and folders on
/// another filesystem than `path` are skipped. Up to four `SCHED_IDLE` threads share
/// one work queue, so wide and deep trees both use spare cores.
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
    let metadata = fs::symlink_metadata(path)
        .ok()
        .filter(fs::Metadata::is_dir)?;
    let walk = Walk {
        queue: Mutex::new(Queue {
            folders: vec![path.to_owned()],
            ..Queue::default()
        }),
        ready: Condvar::new(),
        seen_inodes: Mutex::new(HashSet::new()),
        bytes: AtomicU64::new(0),
        device: metadata.dev(),
        stop,
    };

    let workers = thread::available_parallelism()
        .map_or(1, NonZeroUsize::get)
        .div_ceil(2)
        .clamp(1, MAX_WORKERS);

    thread::scope(|scope| {
        for _ in 1..workers {
            let _ = thread::Builder::new()
                .name("files-folder-walk".into())
                .spawn_scoped(scope, || {
                    stilra_sys::scheduling::idle_thread();
                    walk.run();
                });
        }

        walk.run();
    });

    let failed = walk.queue.into_inner().map_or(true, |queue| queue.failed);

    (!failed && !stop.load(Ordering::Relaxed)).then(|| walk.bytes.into_inner())
}

impl Walk<'_> {
    fn run(&self) {
        while let Some(folder) = self.next() {
            let mut found = Vec::new();
            let read = self.read(&folder, &mut found);
            let Ok(mut queue) = self.queue.lock() else {
                return;
            };

            queue.busy -= 1;
            queue.failed |= !read;
            queue.folders.append(&mut found);
            self.ready.notify_all();
        }
    }

    /// Takes the next folder, or `None` once the tree is done, failed or stopped.
    fn next(&self) -> Option<PathBuf> {
        let mut queue = self.queue.lock().ok()?;

        loop {
            if queue.failed || self.stop.load(Ordering::Relaxed) {
                return None;
            }

            if let Some(folder) = queue.folders.pop() {
                queue.busy += 1;
                return Some(folder);
            }

            if queue.busy == 0 {
                return None;
            }

            queue = self.ready.wait(queue).ok()?;
        }
    }

    /// Adds file bytes of `folder` and collects its subfolders on the same filesystem.
    fn read(&self, folder: &Path, found: &mut Vec<PathBuf>) -> bool {
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return true,
            Err(_) => return false,
        };

        let mut bytes = 0u64;

        for entry in entries {
            if self.stop.load(Ordering::Relaxed) {
                return true;
            }

            let entry = match entry {
                Ok(entry) => entry,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(_) => return false,
            };

            // DirEntry::metadata never follows a symbolic link.
            let metadata = match entry.metadata() {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(_) => return false,
            };

            if metadata.is_dir() {
                if metadata.dev() == self.device {
                    found.push(entry.path());
                }
            } else {
                if metadata.nlink() > 1 {
                    let Ok(mut seen) = self.seen_inodes.lock() else {
                        return false;
                    };
                    if !seen.insert((metadata.dev(), metadata.ino())) {
                        continue;
                    }
                }
                // A symbolic link counts its own length, like the Properties scan.
                bytes = bytes.saturating_add(metadata.len());
            }
        }

        self.bytes.fetch_add(bytes, Ordering::Relaxed);

        true
    }
}

#[cfg(test)]
mod tests {
    use super::measure;
    use std::{fs, sync::atomic::AtomicBool};

    #[test]
    fn hardlinks_are_counted_once() {
        let root = std::env::temp_dir().join(format!(
            "stilra-folder-size-hardlink-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let first = root.join("a");
        let second = root.join("b");
        fs::write(&first, [1u8; 64]).unwrap();
        fs::hard_link(&first, &second).unwrap();

        assert_eq!(measure(&root, &AtomicBool::new(false)), Some(64));
        let _ = fs::remove_dir_all(&root);
    }
}
