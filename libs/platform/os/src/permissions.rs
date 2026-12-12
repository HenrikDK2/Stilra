//! Permission edits that preserve unrelated mode bits.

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

const O_NOFOLLOW: i32 = 0o400000;
const O_DIRECTORY: i32 = 0o200000;
const O_PATH: i32 = 0o10000000;

/// Apply changes to the given mode bits. Recursive changes visit children
/// before changing directory access. Symbolic links are skipped.
pub fn apply(paths: &[PathBuf], mask: u32, mode: u32, recursive: bool) -> io::Result<()> {
    let mut result = Ok(());

    for path in paths {
        if let Err(error) = apply_one(path, mask, mode, recursive) {
            result = Err(error);
        }
    }

    result
}

fn apply_one(path: &Path, mask: u32, mode: u32, recursive: bool) -> io::Result<()> {
    enum Visit {
        Enter(PathBuf),
        Apply(PathBuf),
    }

    let mut pending = vec![Visit::Enter(path.to_owned())];
    let mut result = Ok(());

    while let Some(visit) = pending.pop() {
        match visit {
            Visit::Enter(item) => {
                if recursive && fs::symlink_metadata(&item).is_ok_and(|metadata| metadata.is_dir())
                {
                    let entries = fs::read_dir(&item);
                    pending.push(Visit::Apply(item));

                    match entries {
                        Ok(entries) => {
                            for entry in entries {
                                match entry {
                                    Ok(entry) => pending.push(Visit::Enter(entry.path())),
                                    Err(error) => result = Err(error),
                                }
                            }
                        }
                        Err(error) => result = Err(error),
                    }
                } else {
                    pending.push(Visit::Apply(item));
                }
            }
            Visit::Apply(item) => {
                if let Err(error) = stilra_sys::fs::update_mode(&item, mask, mode) {
                    result = Err(io::Error::other(format!("{}: {error}", item.display())));
                }
            }
        }
    }

    result
}

/// Change a user or group ID on each named inode. The system polkit agent
/// authenticates when the local chown is denied.
pub fn change_owner(
    paths: &[PathBuf],
    user: Option<u32>,
    group: Option<u32>,
    recursive: bool,
) -> io::Result<()> {
    let owner = user.map(|id| format!("+{id}")).unwrap_or_default();
    let identity = group.map_or(owner.clone(), |id| format!("{owner}:+{id}"));
    let chown = find_tool("chown")?;

    let flags = if recursive {
        &["-h", "-R", "-P"][..]
    } else {
        &["-h"][..]
    };
    let args = flags.iter().copied().chain(["--", &identity]);
    let local = Command::new(&chown)
        .args(args.clone())
        .args(paths)
        .output()?;

    if local.status.success() {
        return Ok(());
    }

    let chown = verified_tool(&chown)?;
    let elevated = Command::new("pkexec")
        .arg(chown)
        .args(args)
        .args(paths)
        .stdin(Stdio::null())
        .output()?;

    if elevated.status.success() {
        Ok(())
    } else {
        let detail = String::from_utf8_lossy(&elevated.stderr);
        Err(io::Error::other(if detail.trim().is_empty() {
            "Ownership change was not authorized".to_owned()
        } else {
            detail.trim().to_owned()
        }))
    }
}

fn find_tool(name: &str) -> io::Result<PathBuf> {
    std::env::var_os("PATH")
        .into_iter()
        .flat_map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .filter(|path| path.is_absolute())
        .map(|path| path.join(name))
        .find(|path| path.is_file())
        .ok_or_else(|| io::Error::other(format!("Could not find {name}")))
}

fn is_trusted_mode(uid: u32, mode: u32) -> bool {
    uid == 0 && mode & 0o022 == 0
}

fn is_trusted_entry(item: &fs::Metadata) -> bool {
    is_trusted_mode(item.uid(), item.mode())
}

fn trusted_dir_chain(dir: &Path) -> bool {
    dir.ancestors()
        .all(|path| fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && is_trusted_entry(&m)))
}

/// Helper path in its canonical directory whose every ancestor is root-owned
/// and not group/world-writable (sticky bit does not exempt writable dirs).
/// The final name stays unresolved because multicall binaries (coreutils)
/// dispatch on it, while any symlink target and its ancestors are verified.
fn verified_tool(tool: &Path) -> io::Result<PathBuf> {
    let refuse = || io::Error::other("Could not verify the system helper");
    let name = tool.file_name().ok_or_else(refuse)?;
    let parent = tool.parent().ok_or_else(refuse)?.canonicalize()?;

    if !trusted_dir_chain(&parent) {
        return Err(refuse());
    }

    let resolved = parent.join(name);
    let link_meta = fs::symlink_metadata(&resolved).map_err(|_| refuse())?;

    if link_meta.uid() != 0 {
        return Err(refuse());
    }

    if link_meta.is_symlink() {
        let target = resolved.canonicalize().map_err(|_| refuse())?;
        let target_meta = fs::symlink_metadata(&target).map_err(|_| refuse())?;
        let target_parent = target.parent().ok_or_else(refuse)?;

        if !target_meta.is_file()
            || !is_trusted_entry(&target_meta)
            || !trusted_dir_chain(target_parent)
        {
            return Err(refuse());
        }
    } else if !link_meta.is_file() || !is_trusted_entry(&link_meta) {
        return Err(refuse());
    }

    Ok(resolved)
}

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
/// root-owned and non-group/world-writable so non-root processes cannot swap
/// symlinks during polkit authentication. Exit 126 is `ErrorKind::Interrupted`.
pub fn remove_elevated(items: &[(PathBuf, Seen)]) -> io::Result<()> {
    remove_through(OsStr::new("pkexec"), items)
}

fn remove_through(pkexec: &OsStr, items: &[(PathBuf, Seen)]) -> io::Result<()> {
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

fn invoke_remove(pkexec: &OsStr, rm: &Path, targets: &[PathBuf]) -> io::Result<()> {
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

fn proc_fd_child(dir: &File, name: &OsStr) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd())).join(name)
}

/// Re-check one path by walking its ancestor chain via `O_PATH | O_DIRECTORY | O_NOFOLLOW`.
/// Refuses `/`, symlinks in ancestors, mount points, changed entries, and any
/// ancestor that is non-root-owned or group/world-writable.
fn removable(path: &Path, seen: Seen) -> io::Result<PathBuf> {
    let refuse = |why: &str| io::Error::other(format!("{}: {why}", path.display()));
    let unnamed = || refuse("Not a removable path");
    let untrusted = "Refusing elevated delete under mutable or non-root ancestor";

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

    if !root_meta.is_dir() || !is_trusted_entry(&root_meta) {
        return Err(refuse(untrusted));
    }

    let mut locked_parent = PathBuf::from("/");

    for component in parent.components() {
        let Component::Normal(part) = component else {
            continue;
        };

        dir = open_path(&proc_fd_child(&dir, part), O_DIRECTORY)?;
        let meta = dir.metadata()?;

        if !meta.is_dir() || !is_trusted_entry(&meta) {
            return Err(refuse(untrusted));
        }

        locked_parent.push(part);
    }

    let target = open_path(&proc_fd_child(&dir, name), 0)?;
    let target_meta = target.metadata()?;
    let now = Seen::from_metadata(&target_meta);

    if now != seen {
        return Err(refuse("Changed since the error"));
    }

    if dir.metadata()?.dev() != now.dev {
        return Err(refuse("Mount points are not removed"));
    }

    Ok(locked_parent.join(name))
}

#[cfg(test)]
mod tests;
