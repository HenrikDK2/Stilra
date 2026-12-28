//! Fd-anchored verified removal for the dedicated `stilra-files-remove` Polkit helper.
//!
//! Unlike raw `pkexec rm -rf`, every ancestor traversal uses `O_PATH | O_DIRECTORY | O_NOFOLLOW`
//! and every unlink is anchored to its open parent directory descriptor via `unlink_at`,
//! safely allowing targets under user-owned or sticky directories such as `/home`, `/tmp`,
//! and Trash without following symlinks or crossing mount points.

use std::{
    ffi::{OsStr, OsString},
    fs::{self, File},
    io,
    os::{
        fd::{AsFd, AsRawFd},
        unix::{ffi::OsStrExt, fs::MetadataExt},
    },
    path::{Component, Path, PathBuf},
    process::{Output, Stdio},
};

use stilra_sys::fs::{mount_id, open_directory, unlink_at};

use crate::mountinfo::Mount;

use super::{
    O_DIRECTORY, Opened, Seen, check_elevated_output, check_mounts, open_path, pkexec,
    proc_fd_child, verified_tool,
};

const ELOOP: i32 = 40;
const MAX_HELPER_TARGETS: usize = 4096;

fn real_mount_id(file: &File) -> io::Result<u64> {
    mount_id(file.as_fd())
}

fn has_dot_segment(path: &Path) -> bool {
    path.as_os_str()
        .as_bytes()
        .split(|&byte| byte == b'/')
        .any(|segment| segment == b"." || segment == b"..")
}

/// Walk `path`'s ancestor chain from `/` via `O_PATH | O_DIRECTORY | O_NOFOLLOW`
/// and open the target itself via `O_PATH | O_NOFOLLOW`.
fn open_no_follow_target(path: &Path) -> io::Result<Opened> {
    let refuse = |why: &str| io::Error::other(format!("{}: {why}", path.display()));
    let unnamed = || refuse("Not a valid elevated target path");

    if !path.is_absolute()
        || has_dot_segment(path)
        || path.components().any(|part| {
            matches!(
                part,
                Component::ParentDir | Component::CurDir | Component::Prefix(_)
            )
        })
    {
        return Err(unnamed());
    }

    let name = path.file_name().ok_or_else(unnamed)?;
    let parent = path.parent().ok_or_else(unnamed)?;

    let mut dir = open_path(Path::new("/"), O_DIRECTORY)?;
    let mut locked_parent = PathBuf::from("/");

    for component in parent.components() {
        let Component::Normal(part) = component else {
            continue;
        };

        dir = open_path(&proc_fd_child(&dir, part), O_DIRECTORY)?;
        locked_parent.push(part);
    }

    let target = open_path(&proc_fd_child(&dir, name), 0)?;

    Ok((locked_parent.join(name), dir, target))
}

fn verify_helper_target_with(
    path: &Path,
    seen: Seen,
    mountinfo: impl FnOnce() -> io::Result<Vec<u8>>,
    mut fd_mount_id: impl FnMut(&File) -> io::Result<u64>,
) -> io::Result<(Opened, u64)> {
    let (target_path, parent_dir, target) = open_no_follow_target(path)?;
    let target_meta = target.metadata()?;
    let now = Seen::from_metadata(&target_meta);

    if now != seen {
        return Err(io::Error::other(format!(
            "{}: Changed since the error",
            target_path.display()
        )));
    }

    let parent_mnt_id = fd_mount_id(&parent_dir)?;
    if fd_mount_id(&target)? != parent_mnt_id {
        return Err(io::Error::other(format!(
            "{}: Mount points are not removed",
            target_path.display()
        )));
    }

    let parent_meta = parent_dir.metadata()?;
    // `mount_id` above already enforces same-mount atomically for files and directories
    // (including overlayfs non-directories whose backing `st_dev` differs from the parent).
    // Directories also check `st_dev`; `check_mounts` catches upfront mounts and inner mounts.
    let checked_dev = if target_meta.is_dir() {
        now.dev
    } else {
        parent_meta.dev()
    };

    check_mounts(
        &target_path,
        parent_meta.dev(),
        checked_dev,
        mountinfo(),
        "Mount points are not removed",
    )?;

    Ok(((target_path, parent_dir, target), parent_mnt_id))
}

/// Remove one verified path by walking ancestors with `O_NOFOLLOW`, matching `seen`,
/// refusing mount points and inner mounts, and unlinking relative to open dirfds.
pub fn remove_verified_target(path: &Path, seen: Seen) -> io::Result<()> {
    remove_verified_target_using(
        path,
        seen,
        || fs::read("/proc/self/mountinfo"),
        real_mount_id,
        |parent, name| open_directory(&proc_fd_child(parent, name)),
    )
}

fn remove_verified_target_using(
    path: &Path,
    seen: Seen,
    mut mountinfo: impl FnMut() -> io::Result<Vec<u8>>,
    mut fd_mount_id: impl FnMut(&File) -> io::Result<u64>,
    open_dir: impl FnOnce(&File, &OsStr) -> io::Result<File>,
) -> io::Result<()> {
    let ((target_path, parent_dir, target), parent_mnt_id) =
        verify_helper_target_with(path, seen, &mut mountinfo, &mut fd_mount_id)?;
    let name = target_path
        .file_name()
        .ok_or_else(|| io::Error::other("Not a valid elevated target path"))?;

    if !target.metadata()?.is_dir() {
        return unlink_at(parent_dir.as_fd(), name, false);
    }

    let dir = open_dir(&parent_dir, name)?;
    let dir_meta = dir.metadata()?;
    if !dir_meta.is_dir() || Seen::from_metadata(&dir_meta) != seen {
        return Err(io::Error::other(format!(
            "{}: Changed since the error",
            target_path.display()
        )));
    }

    if fd_mount_id(&dir)? != parent_mnt_id {
        return Err(io::Error::other(format!(
            "{}: Mount points are not removed",
            target_path.display()
        )));
    }

    let mounts = parse_mounts(&target_path, mountinfo())?;
    let canonical = fs::canonicalize(format!("/proc/self/fd/{}", dir.as_raw_fd()))?;
    check_dir_mounts(&canonical, &mounts)?;

    remove_dir_contents(dir, seen.dev, parent_mnt_id, &mounts, &mut fd_mount_id)?;
    unlink_at(parent_dir.as_fd(), name, true)
}

fn parse_mounts(path: &Path, raw: io::Result<Vec<u8>>) -> io::Result<Vec<Mount>> {
    let bytes = raw?;
    let mounts: Vec<_> = crate::mountinfo::parse(&bytes).collect();
    if mounts.is_empty() {
        return Err(io::Error::other(format!(
            "{}: Mount table is unavailable",
            path.display()
        )));
    }
    Ok(mounts)
}

fn check_dir_mounts(canonical: &Path, mounts: &[Mount]) -> io::Result<()> {
    if mounts.iter().any(|mount| mount.point == canonical) {
        return Err(io::Error::other(format!(
            "{}: Mount points are not removed",
            canonical.display()
        )));
    }

    if crate::file_tree::mount_inside(mounts, canonical).is_some() {
        return Err(io::Error::other(format!(
            "{}: Contains a mounted filesystem",
            canonical.display()
        )));
    }

    Ok(())
}

struct DirFrame {
    dir: File,
    entries: fs::ReadDir,
    name: Option<OsString>,
}

fn is_non_directory_or_link(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::NotADirectory || error.raw_os_error() == Some(ELOOP)
}

fn enter_child_dir(
    sub: File,
    root_dev: u64,
    root_mnt_id: u64,
    mounts: &[Mount],
    name: OsString,
    fd_mount_id: &mut impl FnMut(&File) -> io::Result<u64>,
) -> io::Result<DirFrame> {
    if fd_mount_id(&sub)? != root_mnt_id
        || crate::file_tree::crosses_device(root_dev, sub.metadata()?.dev())
    {
        return Err(io::Error::other("Contains a mounted filesystem"));
    }

    let sub_canonical = fs::canonicalize(format!("/proc/self/fd/{}", sub.as_raw_fd()))?;
    check_dir_mounts(&sub_canonical, mounts)?;
    let entries = fs::read_dir(format!("/proc/self/fd/{}", sub.as_raw_fd()))?;
    Ok(DirFrame {
        dir: sub,
        entries,
        name: Some(name),
    })
}

fn remove_dir_contents(
    root_dir: File,
    root_dev: u64,
    root_mnt_id: u64,
    mounts: &[Mount],
    fd_mount_id: &mut impl FnMut(&File) -> io::Result<u64>,
) -> io::Result<()> {
    let entries = fs::read_dir(format!("/proc/self/fd/{}", root_dir.as_raw_fd()))?;
    let mut stack = vec![DirFrame {
        dir: root_dir,
        entries,
        name: None,
    }];

    while let Some(mut frame) = stack.pop() {
        let Some(entry) = frame.entries.next() else {
            drop(frame.entries);
            drop(frame.dir);
            if let Some(child_name) = frame.name
                && let Some(parent) = stack.last()
            {
                unlink_at(parent.dir.as_fd(), &child_name, true)?;
            }

            continue;
        };

        let entry = entry?;
        let child_name = entry.file_name();
        match open_directory(&proc_fd_child(&frame.dir, &child_name)) {
            Ok(sub) => {
                let child =
                    enter_child_dir(sub, root_dev, root_mnt_id, mounts, child_name, fd_mount_id)?;
                stack.push(frame);
                stack.push(child);
            }
            Err(error) if is_non_directory_or_link(&error) => {
                unlink_at(frame.dir.as_fd(), &child_name, false)?;
                stack.push(frame);
            }
            Err(error) => return Err(error),
        }
    }

    Ok(())
}

fn installed_remove_helper(path: &Path) -> io::Result<PathBuf> {
    if !path.is_absolute()
        || !path.ends_with("libexec/stilra-files-remove")
        || has_dot_segment(path)
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    verified_tool(path)
}

/// Permanently remove verified paths via the installed `stilra-files-remove` Polkit helper.
/// Pre-validates every target before invoking `pkexec` so invalid paths, symlinks in
/// ancestors, changed entries, or mount points fail without showing an auth prompt.
pub fn remove_elevated_with_helper(helper: &Path, items: &[(PathBuf, Seen)]) -> io::Result<()> {
    remove_elevated_with_helper_using(
        helper,
        items,
        installed_remove_helper,
        || fs::read("/proc/self/mountinfo"),
        real_mount_id,
        run_pkexec_helper,
    )
}

fn remove_elevated_with_helper_using(
    helper: &Path,
    items: &[(PathBuf, Seen)],
    verify_helper: impl FnOnce(&Path) -> io::Result<PathBuf>,
    mut mountinfo: impl FnMut() -> io::Result<Vec<u8>>,
    mut fd_mount_id: impl FnMut(&File) -> io::Result<u64>,
    run: impl FnOnce(&Path, &[OsString]) -> io::Result<Output>,
) -> io::Result<()> {
    if items.is_empty() {
        return Ok(());
    }

    if items.len() > MAX_HELPER_TARGETS {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Too many items for administrator delete",
        ));
    }

    let verified_helper = verify_helper(helper)?;
    let mut args = Vec::with_capacity(1 + items.len() * 2);
    args.push(OsString::from("--"));
    for (path, seen) in items {
        let ((target_path, _, _), _) =
            verify_helper_target_with(path, *seen, &mut mountinfo, &mut fd_mount_id)?;
        args.push(OsString::from(seen.encode()));
        args.push(target_path.into_os_string());
    }

    check_elevated_output(run(&verified_helper, &args)?)
}

fn run_pkexec_helper(verified_helper: &Path, args: &[OsString]) -> io::Result<Output> {
    let mut command = pkexec().ok_or_else(|| io::Error::other("Polkit unavailable"))?;
    command.arg(verified_helper).args(args);
    command.stdin(Stdio::null()).output()
}

#[cfg(test)]
mod tests;
