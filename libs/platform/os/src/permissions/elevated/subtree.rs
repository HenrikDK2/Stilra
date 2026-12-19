//! Dirfd-anchored iterative subtree verification for elevated recursive `chown`.

use std::{
    ffi::OsStr,
    fs::{self, File},
    io,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    path::Path,
};

use super::{Seen, open_dir_nofollow, open_path, proc_fd_child};
use crate::permissions::trusted::is_trusted_mode;

pub(super) struct SubtreePolicy<'a> {
    pub(super) is_trusted_dir: &'a dyn Fn(&fs::Metadata) -> bool,
    pub(super) is_trusted_entry: &'a dyn Fn(&fs::Metadata) -> bool,
    pub(super) child_dev: &'a dyn Fn(&fs::Metadata) -> u64,
}

impl SubtreePolicy<'static> {
    pub(super) fn production() -> Self {
        Self {
            is_trusted_dir: &|meta| is_trusted_mode(meta.uid(), meta.mode()),
            is_trusted_entry: &|meta| meta.uid() == 0,
            child_dev: &MetadataExt::dev,
        }
    }
}

/// Verify a directory and its entire subtree before elevated recursive `chown`.
/// Walks strictly via `O_DIRECTORY | O_NOFOLLOW` and `O_PATH | O_NOFOLLOW` anchored
/// to `/proc/self/fd/<dirfd>/<name>` (no path re-resolution). Rejects non-root or
/// group/world-writable directories, non-root interior entries, symbolic links,
/// cross-device mounts (for both files and directories), and unreadable directories.
pub(super) fn verify_recursive_subtree_with(
    display_path: &Path,
    parent_dir: &File,
    name: &OsStr,
    expected: Seen,
    policy: &SubtreePolicy<'_>,
) -> io::Result<()> {
    let refuse = |why: &str| io::Error::other(format!("{}: {why}", display_path.display()));
    let root_dir = open_dir_nofollow(&proc_fd_child(parent_dir, name))?;
    let root_meta = root_dir.metadata()?;

    if !root_meta.is_dir() || Seen::from_metadata(&root_meta) != expected {
        return Err(refuse("Changed during verification"));
    }

    if !(policy.is_trusted_dir)(&root_meta) {
        return Err(refuse(
            "Refusing elevated recursive ownership change on mutable or non-root directory",
        ));
    }

    let root_entries = fs::read_dir(format!("/proc/self/fd/{}", root_dir.as_raw_fd()))?;
    let mut stack = vec![(root_dir, root_entries)];

    while let Some(next_entry) = stack.last_mut().map(|(_, entries)| entries.next()) {
        let Some(entry) = next_entry else {
            stack.pop();
            continue;
        };
        let entry = entry?;
        let child_name = entry.file_name();
        let next_dir = {
            let (dir, _) = stack
                .last()
                .ok_or_else(|| refuse("Subtree traversal state lost"))?;
            let child = open_path(&proc_fd_child(dir, &child_name), 0)?;
            let child_meta = child.metadata()?;

            if child_meta.file_type().is_symlink() {
                return Err(refuse(
                    "Refusing elevated recursive ownership change containing symbolic links",
                ));
            }

            if (policy.child_dev)(&child_meta) != expected.dev {
                return Err(refuse(
                    "Refusing elevated recursive ownership change across mount points",
                ));
            }

            if child_meta.is_dir() {
                if !(policy.is_trusted_dir)(&child_meta) {
                    return Err(refuse(
                        "Refusing elevated recursive ownership change across mutable or non-root subtree",
                    ));
                }

                let child_dir = open_dir_nofollow(&proc_fd_child(dir, &child_name))?;
                let opened_meta = child_dir.metadata()?;

                if Seen::from_metadata(&opened_meta) != Seen::from_metadata(&child_meta)
                    || !(policy.is_trusted_dir)(&opened_meta)
                {
                    return Err(refuse("Changed during verification"));
                }

                let child_entries =
                    fs::read_dir(format!("/proc/self/fd/{}", child_dir.as_raw_fd()))?;
                Some((child_dir, child_entries))
            } else if !(policy.is_trusted_entry)(&child_meta) {
                return Err(refuse(
                    "Refusing elevated recursive ownership change across non-root subtree",
                ));
            } else {
                None
            }
        };

        if let Some(frame) = next_dir {
            stack.push(frame);
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests;
