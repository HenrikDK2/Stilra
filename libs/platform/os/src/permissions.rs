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

mod trusted;
use trusted::{find_tool, trusted_dir};
pub use trusted::{pkexec, verified_tool};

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

    let mut verified_targets = Vec::with_capacity(paths.len());

    for path in paths {
        verified_targets.push(
            verified_elevated_target(
                path,
                "Refusing elevated ownership change under mutable or non-root ancestor",
            )?
            .0,
        );
    }

    let chown = verified_tool(&chown)?;
    let elevated = Command::new(verified_tool(&find_tool("pkexec")?)?)
        .arg(chown)
        .args(args)
        .args(&verified_targets)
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

/// Walk `path`'s ancestor chain via `O_PATH | O_DIRECTORY | O_NOFOLLOW` and open the
/// target itself with `O_PATH | O_NOFOLLOW`. Refuses relative paths, `.`/`..`, `/`,
/// symlinks in ancestors, and any mutable or non-root-owned ancestor (including
/// non-root-owned children of the sticky Nix store).
fn verified_elevated_target(path: &Path, untrusted: &str) -> io::Result<(PathBuf, File, File)> {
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

/// Re-check one path by walking its ancestor chain via `O_PATH | O_DIRECTORY | O_NOFOLLOW`.
/// Refuses `/`, symlinks in ancestors, mount points, changed entries, and any
/// mutable ancestor, including non-root-owned children of the sticky Nix store.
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
    let mounts = fs::read("/proc/self/mountinfo")?;

    if parent_meta.dev() != now.dev
        || crate::mountinfo::parse(&mounts).any(|mount| mount.point == target_path)
    {
        return Err(refuse("Mount points are not removed"));
    }

    Ok(target_path)
}

#[cfg(test)]
mod tests;
