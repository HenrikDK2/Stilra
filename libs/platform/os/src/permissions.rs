//! Permission edits that preserve unrelated mode bits.

use std::{
    ffi::OsStr,
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
};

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

/// Helper path in its canonical directory whose every ancestor is root-owned
/// and not group/world-writable. The final name stays unresolved because
/// multicall binaries (coreutils) dispatch on it. A sticky root-owned
/// directory (the Nix store) passes because other users cannot replace its
/// root-owned entries.
fn verified_tool(tool: &Path) -> io::Result<PathBuf> {
    let name = tool
        .file_name()
        .ok_or_else(|| io::Error::other("Could not verify the system helper"))?;
    let tool = tool
        .parent()
        .ok_or_else(|| io::Error::other("Could not verify the system helper"))?
        .canonicalize()?
        .join(name);

    if tool.ancestors().all(|path| {
        fs::metadata(path).is_ok_and(|item| {
            item.uid() == 0 && (item.mode() & 0o022 == 0 || item.mode() & 0o1000 != 0)
        })
    }) {
        Ok(tool)
    } else {
        Err(io::Error::other(
            "Could not verify the system ownership helper",
        ))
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

        Ok(Self {
            kind: item.mode() & 0o170000,
            dev: item.dev(),
            ino: item.ino(),
        })
    }
}

/// Permanently remove the named paths as root through the system polkit
/// agent: `pkexec <rm> -rf --one-file-system -- <paths>`. Each path is
/// checked again against what the failed local attempt saw. Exit 126
/// (authentication dismissed) is `ErrorKind::Interrupted`.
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
    let elevated = Command::new(pkexec)
        .arg(rm)
        .args(["-rf", "--one-file-system", "--"])
        .args(&targets)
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

/// Re-check one path and return its parent-canonical form. Refuses `/`,
/// mount points and entries that changed since the error.
fn removable(path: &Path, seen: Seen) -> io::Result<PathBuf> {
    let refuse = |why: &str| io::Error::other(format!("{}: {why}", path.display()));
    let unnamed = || refuse("Not a removable path");
    let name = path
        .file_name()
        .filter(|_| path.components().all(|part| part != Component::ParentDir))
        .ok_or_else(unnamed)?;
    let path = path
        .parent()
        .ok_or_else(unnamed)?
        .canonicalize()?
        .join(name);
    let now = Seen::of(&path)?;

    if now != seen {
        return Err(refuse("Changed since the error"));
    }

    let parent = path.parent().ok_or_else(unnamed)?;

    if fs::metadata(parent)?.dev() != now.dev {
        return Err(refuse("Mount points are not removed"));
    }

    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn fixture(code: i32) -> (PathBuf, PathBuf, PathBuf, Vec<(PathBuf, Seen)>) {
        let dir = PathBuf::from(format!(
            "/tmp/remove-elevated-{}-{code}-{}",
            std::process::id(),
            crate::random::hex(4).unwrap()
        ));
        fs::create_dir_all(dir.join("tree/inner")).unwrap();
        fs::write(dir.join("tree/inner/file"), b"x").unwrap();
        fs::write(dir.join("-dash"), b"x").unwrap();
        let log = dir.join("log");
        let pkexec = dir.join("pkexec");
        let body = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n\
             if [ {code} = 0 ]; then exec \"$@\"; fi\nexit {code}\n",
            log.display()
        );
        fs::write(&pkexec, body).unwrap();
        fs::set_permissions(&pkexec, fs::Permissions::from_mode(0o755)).unwrap();
        let items = ["tree", "-dash"]
            .map(|name| {
                let path = dir.join(name);
                let seen = Seen::of(&path).unwrap();
                (path, seen)
            })
            .to_vec();

        (dir, pkexec, log, items)
    }

    #[test]
    fn success_removes_all_paths_in_one_call() {
        let (dir, pkexec, log, items) = fixture(0);
        remove_through(pkexec.as_os_str(), &items).unwrap();
        assert!(!dir.join("tree").exists() && !dir.join("-dash").exists());
        let args = fs::read_to_string(&log).unwrap();
        assert!(args.contains("-rf\n--one-file-system\n--\n"), "{args}");
        assert_eq!(args.matches("/tree\n").count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn dismissed_authentication_is_a_cancel() {
        let (dir, pkexec, _, items) = fixture(126);
        let error = remove_through(pkexec.as_os_str(), &items).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        assert!(dir.join("tree").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_authentication_is_an_error() {
        let (dir, pkexec, _, items) = fixture(127);
        let error = remove_through(pkexec.as_os_str(), &items).unwrap_err();
        assert_ne!(error.kind(), io::ErrorKind::Interrupted);
        assert!(dir.join("tree").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn changed_or_unsafe_paths_never_reach_pkexec() {
        let (dir, pkexec, log, items) = fixture(0);
        fs::remove_dir_all(dir.join("tree")).unwrap();
        fs::write(dir.join("tree"), b"now a file").unwrap();
        let error = remove_through(pkexec.as_os_str(), &items).unwrap_err();
        assert!(error.to_string().contains("Changed"), "{error}");

        for path in ["/", "/proc"] {
            let path = PathBuf::from(path);
            let seen = Seen::of(&path).unwrap();
            assert!(remove_through(pkexec.as_os_str(), &[(path, seen)]).is_err());
        }

        assert!(!log.exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
