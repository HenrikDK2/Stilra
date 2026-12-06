//! Permission edits that preserve unrelated mode bits.

use std::{
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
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
    let chown = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .filter(|path| path.is_absolute())
        .map(|path| path.join("chown"))
        .find(|path| path.is_file())
        .ok_or_else(|| io::Error::other("Could not find chown"))?;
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

    let chown = chown.canonicalize()?;

    if !chown.ancestors().all(|path| {
        fs::metadata(path).is_ok_and(|item| item.uid() == 0 && item.mode() & 0o022 == 0)
    }) {
        return Err(io::Error::other(
            "Could not verify the system ownership helper",
        ));
    }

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
