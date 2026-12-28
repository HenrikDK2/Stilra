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
    process::{Command, Output, Stdio},
};

use stilra_sys::fs::open_directory;

use super::trusted::{find_tool, pkexec, trusted_dir, verified_tool};

mod remove;
mod subtree;
pub use remove::{remove_elevated_with_helper, remove_verified_target};
use subtree::{SubtreePolicy, verify_recursive_subtree_with};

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

    pub fn encode(self) -> String {
        format!("{:o}:{}:{}", self.kind, self.dev, self.ino)
    }

    pub fn parse(text: &str) -> Option<Self> {
        let (kind, rest) = text.split_once(':')?;
        let (dev, ino) = rest.split_once(':')?;
        if kind.starts_with('+') || dev.starts_with('+') || ino.starts_with('+') {
            return None;
        }

        let kind = u32::from_str_radix(kind, 8).ok()?;
        if !matches!(
            kind,
            0o010000 | 0o020000 | 0o040000 | 0o060000 | 0o100000 | 0o120000 | 0o140000
        ) {
            return None;
        }

        Some(Self {
            kind,
            dev: dev.parse().ok()?,
            ino: ino.parse().ok()?,
        })
    }
}

/// Permanently remove the named paths as root through the system polkit
/// agent: `pkexec --disable-internal-agent <rm> -rf --one-file-system -- <paths>`.
/// Each path is verified via non-symlink dirfd traversal and requires every
/// ancestor to be protected against non-root renames (including root-owned
/// children of the sticky Nix store). Exit 126 is `ErrorKind::Interrupted`.
pub fn remove_elevated(items: &[(PathBuf, Seen)]) -> io::Result<()> {
    if items.is_empty() {
        return Ok(());
    }

    let mut command = pkexec().ok_or_else(|| io::Error::other("Polkit unavailable"))?;
    let targets = collect_removable(items)?;
    let rm = verified_tool(&find_tool("rm")?)?;

    run_rm_command(&mut command, &rm, &targets)
}

fn collect_removable(items: &[(PathBuf, Seen)]) -> io::Result<Vec<PathBuf>> {
    let mut targets = Vec::with_capacity(items.len());

    for (path, seen) in items {
        targets.push(removable(path, *seen)?);
    }

    Ok(targets)
}

#[cfg(test)]
pub(super) fn remove_through(pkexec: &OsStr, items: &[(PathBuf, Seen)]) -> io::Result<()> {
    if items.is_empty() {
        return Ok(());
    }

    let targets = collect_removable(items)?;
    let rm = verified_tool(&find_tool("rm")?)?;

    invoke_remove(pkexec, &rm, &targets)
}

#[cfg(test)]
pub(super) fn invoke_remove(pkexec: &OsStr, rm: &Path, targets: &[PathBuf]) -> io::Result<()> {
    let mut command = Command::new(pkexec);
    stilra_sys::event::restore_signals_in_child(&mut command);
    run_rm_command(&mut command, rm, targets)
}

fn run_rm_command(command: &mut Command, rm: &Path, targets: &[PathBuf]) -> io::Result<()> {
    let elevated = command
        .arg(rm)
        .args(["-rf", "--one-file-system", "--"])
        .args(targets)
        .stdin(Stdio::null())
        .output()?;

    check_elevated_output(elevated)
}

fn check_elevated_output(elevated: Output) -> io::Result<()> {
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

/// An opened target: its path, its parent directory and itself.
type Opened = (PathBuf, File, File);

/// Walk `path`'s ancestor chain via `O_PATH | O_DIRECTORY | O_NOFOLLOW` and open the
/// target itself with `O_PATH | O_NOFOLLOW`. Refuses relative paths, `.`/`..`, `/`,
/// symlinks in ancestors, and any mutable or non-root-owned ancestor (including
/// non-root-owned children of the sticky Nix store).
pub(super) fn verified_elevated_target(path: &Path, untrusted: &str) -> io::Result<Opened> {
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

fn verified_elevated_chown_target_with(
    path: &Path,
    recursive: bool,
    mountinfo: impl FnOnce() -> io::Result<Vec<u8>>,
    policy: &SubtreePolicy<'_>,
) -> io::Result<PathBuf> {
    let opened = verified_elevated_target(
        path,
        "Refusing elevated ownership change under mutable or non-root ancestor",
    )?;

    check_chown(opened, recursive, mountinfo, policy)
}

/// The rules for a target below trusted ancestors: with `recursive`, no mounts and a subtree that
/// `policy` accepts.
fn check_chown(
    (target_path, parent_dir, target): Opened,
    recursive: bool,
    mountinfo: impl FnOnce() -> io::Result<Vec<u8>>,
    policy: &SubtreePolicy<'_>,
) -> io::Result<PathBuf> {
    if recursive {
        let parent_meta = parent_dir.metadata()?;
        let target_meta = target.metadata()?;

        check_mounts(
            &target_path,
            parent_meta.dev(),
            target_meta.dev(),
            mountinfo(),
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
                policy,
            )?;
        }
    }

    Ok(target_path)
}

pub(super) fn verified_elevated_chown_target(path: &Path, recursive: bool) -> io::Result<PathBuf> {
    verified_elevated_chown_target_with(
        path,
        recursive,
        || fs::read("/proc/self/mountinfo"),
        &SubtreePolicy::production(),
    )
}

fn removable_with(
    path: &Path,
    seen: Seen,
    mountinfo: impl FnOnce() -> io::Result<Vec<u8>>,
) -> io::Result<PathBuf> {
    let opened = verified_elevated_target(
        path,
        "Refusing elevated delete under mutable or non-root ancestor",
    )?;

    check_removal(opened, seen, mountinfo)
}

/// The rules for a target below trusted ancestors: unchanged since `seen`, and no mounts.
fn check_removal(
    (target_path, dir, target): Opened,
    seen: Seen,
    mountinfo: impl FnOnce() -> io::Result<Vec<u8>>,
) -> io::Result<PathBuf> {
    let refuse = |why: &str| io::Error::other(format!("{}: {why}", target_path.display()));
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
        mountinfo(),
        "Mount points are not removed",
    )?;

    Ok(target_path)
}

/// Re-check one path by walking its ancestor chain via `O_PATH | O_DIRECTORY | O_NOFOLLOW`.
/// Refuses `/`, symlinks in ancestors, mount points (including mounts inside the target),
/// unreadable mountinfo, changed entries, and any mutable ancestor, including non-root-owned
/// children of the sticky Nix store.
fn removable(path: &Path, seen: Seen) -> io::Result<PathBuf> {
    removable_with(path, seen, || fs::read("/proc/self/mountinfo"))
}

#[cfg(test)]
mod tests;
