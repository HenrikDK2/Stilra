//! Elevated filesystem operations verified before invoking `pkexec`.
//!
//! Every target is walked from `/` via `O_PATH | O_DIRECTORY | O_NOFOLLOW` so
//! symlinks or mutable/non-root ancestors can never redirect root operations.
//! Mount checks fail closed when `/proc/self/mountinfo` is unreadable or empty.

use std::{
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io,
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
};

use super::trusted::{find_tool, is_trusted_mode, trusted_dir, verified_tool};

const O_NOFOLLOW: i32 = 0o400000;
const O_DIRECTORY: i32 = 0o200000;
const O_PATH: i32 = 0o10000000;

/// What a path looked like when a local delete failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    kind: u32,
    dev: u64,
    ino: u64,
}

impl Seen {
    pub fn of(path: &Path) -> io::Result<Self> {
        let item = fs::symlink_metadata(path)?;

        Ok(Self::from_metadata(&item))
    }

    fn from_metadata(item: &fs::Metadata) -> Self {
        Self {
            kind: item.mode() & 0o170000,
            dev: item.dev(),
            ino: item.ino(),
        }
    }
}

/// Permanently remove the named paths as root through the system polkit
/// agent: `pkexec <rm> -rf --one-file-system -- <paths>`. Each path is
/// verified via non-symlink dirfd traversal and requires every ancestor to be
/// protected against non-root renames (including root-owned children of the
/// sticky Nix store). Exit 126 is `ErrorKind::Interrupted`.
pub fn remove_elevated(items: &[(PathBuf, Seen)]) -> io::Result<()> {
    if items.is_empty() {
        return Ok(());
    }

    let pkexec = verified_tool(&find_tool("pkexec")?)?;

    remove_through(pkexec.as_os_str(), items)
}

pub(super) fn remove_through(pkexec: &OsStr, items: &[(PathBuf, Seen)]) -> io::Result<()> {
    if items.is_empty() {
        return Ok(());
    }

    let mut targets = Vec::with_capacity(items.len());

    for (path, seen) in items {
        targets.push(removable(path, *seen)?);
    }

    let rm = verified_tool(&find_tool("rm")?)?;

    invoke_remove(pkexec, &rm, &targets)
}

pub(super) fn invoke_remove(pkexec: &OsStr, rm: &Path, targets: &[PathBuf]) -> io::Result<()> {
    let elevated = Command::new(pkexec)
        .arg(rm)
        .args(["-rf", "--one-file-system", "--"])
        .args(targets)
        .stdin(Stdio::null())
        .output()?;

    match elevated.status.code() {
        Some(0) => Ok(()),
        Some(126) => Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Authentication was dismissed",
        )),
        Some(127) => Err(io::Error::other("Administrator authentication failed")),
        _ => {
            let detail = String::from_utf8_lossy(&elevated.stderr);
            Err(io::Error::other(if detail.trim().is_empty() {
                "Administrator delete failed".to_owned()
            } else {
                detail.trim().to_owned()
            }))
        }
    }
}

fn open_path(path: &Path, flags: i32) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(O_PATH | O_NOFOLLOW | flags)
        .open(path)
}

fn open_dir_nofollow(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(O_DIRECTORY | O_NOFOLLOW)
        .open(path)
}

fn proc_fd_child(dir: &File, name: &OsStr) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd())).join(name)
}

fn check_mounts(
    target_path: &Path,
    parent_dev: u64,
    target_dev: u64,
    mountinfo: io::Result<Vec<u8>>,
    on_mount: &str,
) -> io::Result<()> {
    let refuse = |why: &str| io::Error::other(format!("{}: {why}", target_path.display()));
    let bytes = mountinfo?;
    let mounts: Vec<_> = crate::mountinfo::parse(&bytes).collect();

    if mounts.is_empty() {
        return Err(refuse("Mount table is unavailable"));
    }

    if parent_dev != target_dev || mounts.iter().any(|mount| mount.point == target_path) {
        return Err(refuse(on_mount));
    }

    if crate::file_tree::mount_inside(&mounts, target_path).is_some() {
        return Err(refuse("Contains a mounted filesystem"));
    }

    Ok(())
}

/// Walk `path`'s ancestor chain via `O_PATH | O_DIRECTORY | O_NOFOLLOW` and open the
/// target itself with `O_PATH | O_NOFOLLOW`. Refuses relative paths, `.`/`..`, `/`,
/// symlinks in ancestors, and any mutable or non-root-owned ancestor (including
/// non-root-owned children of the sticky Nix store).
pub(super) fn verified_elevated_target(
    path: &Path,
    untrusted: &str,
) -> io::Result<(PathBuf, File, File)> {
    let refuse = |why: &str| io::Error::other(format!("{}: {why}", path.display()));
    let unnamed = || refuse("Not a valid elevated target path");

    if !path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
    {
        return Err(unnamed());
    }

    let name = path.file_name().ok_or_else(unnamed)?;
    let parent = path.parent().ok_or_else(unnamed)?;

    let mut dir = open_path(Path::new("/"), O_DIRECTORY)?;
    let root_meta = dir.metadata()?;

    if !trusted_dir(Path::new("/"), &root_meta) {
        return Err(refuse(untrusted));
    }

    let mut locked_parent = PathBuf::from("/");

    for component in parent.components() {
        let Component::Normal(part) = component else {
            continue;
        };

        dir = open_path(&proc_fd_child(&dir, part), O_DIRECTORY)?;
        locked_parent.push(part);
        let meta = dir.metadata()?;

        if !trusted_dir(&locked_parent, &meta) {
            return Err(refuse(untrusted));
        }
    }

    let target = open_path(&proc_fd_child(&dir, name), 0)?;
    let target_meta = target.metadata()?;
    let parent_meta = dir.metadata()?;

    // The sticky store protects only root-owned children from its build group.
    // Never hand pkexec a mutable name even when its inode matched before auth.
    if parent_meta.mode() & 0o022 != 0 && target_meta.uid() != 0 {
        return Err(refuse(untrusted));
    }

    Ok((locked_parent.join(name), dir, target))
}

/// Verify a directory and its entire subtree before elevated recursive `chown`.
/// Walks strictly via `O_DIRECTORY | O_NOFOLLOW` and `O_PATH | O_NOFOLLOW` anchored
/// to `/proc/self/fd/<dirfd>/<name>` (no path re-resolution). Rejects non-root or
/// group/world-writable directories, non-root interior entries, symbolic links,
/// cross-device mounts, and unreadable directories (fail closed).
fn verify_recursive_subtree_with(
    display_path: &Path,
    parent_dir: &File,
    name: &OsStr,
    expected: Seen,
    is_trusted_dir: impl Fn(&fs::Metadata) -> bool,
    is_trusted_entry: impl Fn(&fs::Metadata) -> bool,
) -> io::Result<()> {
    let refuse = |why: &str| io::Error::other(format!("{}: {why}", display_path.display()));
    let root_dir = open_dir_nofollow(&proc_fd_child(parent_dir, name))?;
    let root_meta = root_dir.metadata()?;

    if !root_meta.is_dir() || Seen::from_metadata(&root_meta) != expected {
        return Err(refuse("Changed during verification"));
    }

    if !is_trusted_dir(&root_meta) {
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

            if child_meta.is_dir() {
                if child_meta.dev() != expected.dev {
                    return Err(refuse(
                        "Refusing elevated recursive ownership change across mount points",
                    ));
                }

                if !is_trusted_dir(&child_meta) {
                    return Err(refuse(
                        "Refusing elevated recursive ownership change across mutable or non-root subtree",
                    ));
                }

                let child_dir = open_dir_nofollow(&proc_fd_child(dir, &child_name))?;
                let opened_meta = child_dir.metadata()?;

                if Seen::from_metadata(&opened_meta) != Seen::from_metadata(&child_meta)
                    || !is_trusted_dir(&opened_meta)
                {
                    return Err(refuse("Changed during verification"));
                }

                let child_entries =
                    fs::read_dir(format!("/proc/self/fd/{}", child_dir.as_raw_fd()))?;
                Some((child_dir, child_entries))
            } else if !is_trusted_entry(&child_meta) {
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

pub(super) fn verified_elevated_chown_target(path: &Path, recursive: bool) -> io::Result<PathBuf> {
    let (target_path, parent_dir, target) = verified_elevated_target(
        path,
        "Refusing elevated ownership change under mutable or non-root ancestor",
    )?;

    if recursive {
        let parent_meta = parent_dir.metadata()?;
        let target_meta = target.metadata()?;

        check_mounts(
            &target_path,
            parent_meta.dev(),
            target_meta.dev(),
            fs::read("/proc/self/mountinfo"),
            "Mount points are not modified recursively",
        )?;

        if target_meta.is_dir() {
            let name = target_path
                .file_name()
                .ok_or_else(|| io::Error::other("Not a valid elevated target path"))?;
            verify_recursive_subtree_with(
                &target_path,
                &parent_dir,
                name,
                Seen::from_metadata(&target_meta),
                |meta| is_trusted_mode(meta.uid(), meta.mode()),
                |meta| meta.uid() == 0,
            )?;
        }
    }

    Ok(target_path)
}

/// Re-check one path by walking its ancestor chain via `O_PATH | O_DIRECTORY | O_NOFOLLOW`.
/// Refuses `/`, symlinks in ancestors, mount points (including mounts inside the target),
/// unreadable mountinfo, changed entries, and any mutable ancestor, including non-root-owned
/// children of the sticky Nix store.
fn removable(path: &Path, seen: Seen) -> io::Result<PathBuf> {
    let refuse = |why: &str| io::Error::other(format!("{}: {why}", path.display()));
    let (target_path, dir, target) = verified_elevated_target(
        path,
        "Refusing elevated delete under mutable or non-root ancestor",
    )?;
    let target_meta = target.metadata()?;
    let now = Seen::from_metadata(&target_meta);

    if now != seen {
        return Err(refuse("Changed since the error"));
    }

    let parent_meta = dir.metadata()?;
    check_mounts(
        &target_path,
        parent_meta.dev(),
        now.dev,
        fs::read("/proc/self/mountinfo"),
        "Mount points are not removed",
    )?;

    Ok(target_path)
}

#[cfg(test)]
mod tests;
