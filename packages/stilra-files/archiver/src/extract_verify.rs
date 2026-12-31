use std::{
    collections::HashMap,
    fs, io,
    path::{Component, Path, PathBuf},
    sync::atomic::Ordering,
};

use files_transfer::Progress;

pub fn verify_children(root: &Path, progress: &Progress) -> io::Result<Vec<PathBuf>> {
    let items = root
        .read_dir()?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<io::Result<Vec<_>>>()?;
    verify(root, items, false, progress, None)
}

/// Account for listed members against the actual staged tree, without following
/// archive symlinks. Duplicate paths cannot all survive publication.
pub struct Expected {
    entries: HashMap<PathBuf, u64>,
    sizes_unknown: bool,
    unique: bool,
}

impl Expected {
    pub fn new(listing: &crate::archiver::Listing) -> Self {
        let entries: HashMap<_, _> = listing.entries.iter().cloned().collect();
        Self {
            unique: entries.len() == listing.entries.len() && !entries.is_empty(),
            entries,
            sizes_unknown: listing.sizes_unknown,
        }
    }

    pub fn complete(&self) -> bool {
        self.unique && self.entries.keys().all(|path| path.as_os_str().is_empty())
    }
}

pub fn verify(
    root: &Path,
    items: Vec<PathBuf>,
    wrapped: bool,
    progress: &Progress,
    mut expected: Option<&mut Expected>,
) -> io::Result<Vec<PathBuf>> {
    let mut pending = items.clone();
    let mut skipped = Vec::new();

    while let Some(path) = pending.pop() {
        if progress.cancel.load(Ordering::Relaxed) {
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }

        let data = path.symlink_metadata()?;

        if let Some(expected) = &mut expected {
            let relative = path
                .strip_prefix(root)
                .map_err(|_| io::Error::other("staged member outside extraction root"))?;
            if let Some(size) = expected.entries.get(relative)
                && (expected.sizes_unknown || !data.is_file() || data.len() == *size)
            {
                expected.entries.remove(relative);
            }
        }

        if data.is_dir() {
            for entry in path.read_dir()? {
                pending.push(entry?.path());
            }
        } else if data.is_symlink() {
            let relative = path
                .strip_prefix(root)
                .map_err(|_| io::Error::other("staged member outside extraction root"))?;
            let depth = relative.components().count().saturating_sub(1);
            let boundary = usize::from(!wrapped);
            let target = path.read_link()?;

            if !safe_link(&target, depth, boundary) {
                fs::remove_file(&path)?;
                skipped.push(relative.to_owned());
            }
        } else if !data.is_file() {
            fs::remove_file(&path)?;
            let relative = path
                .strip_prefix(root)
                .map_err(|_| io::Error::other("staged member outside extraction root"))?;
            skipped.push(relative.to_owned());
        }
    }

    progress
        .archive_skipped
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .extend(skipped);

    let mut remaining = Vec::new();

    for path in items {
        if stilra_os_files::file_tree::entry_exists(&path)? {
            remaining.push(path);
        }
    }

    Ok(remaining)
}

fn safe_link(target: &Path, mut depth: usize, boundary: usize) -> bool {
    if depth < boundary {
        return false;
    }

    let mut descended = false;

    for part in target.components() {
        match part {
            Component::Normal(_) => {
                descended = true;
                depth += 1;
            }
            Component::ParentDir if depth > boundary && !descended => depth -= 1,
            Component::CurDir => {}
            _ => return false,
        }
    }

    depth >= boundary
}
