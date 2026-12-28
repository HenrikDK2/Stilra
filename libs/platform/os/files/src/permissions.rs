//! Permission edits that preserve unrelated mode bits.

use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

mod elevated;
mod trusted;

use elevated::verified_elevated_chown_target;
pub use elevated::{Seen, remove_elevated, remove_elevated_with_helper, remove_verified_target};
#[cfg(test)]
use elevated::{invoke_remove, remove_through, verified_elevated_target};
use trusted::find_tool;
pub use trusted::{pkexec, verified_tool};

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
    if paths.is_empty() {
        return Ok(());
    }

    let owner = user.map(|id| format!("+{id}")).unwrap_or_default();
    let identity = group.map_or(owner.clone(), |id| format!("{owner}:+{id}"));
    let chown = find_tool("chown")?;

    let flags = if recursive {
        &["-h", "-R", "-P"][..]
    } else {
        &["-h"][..]
    };
    let args = flags.iter().copied().chain(["--", &identity]);
    let mut command = Command::new(&chown);
    stilra_sys::event::restore_signals_in_child(&mut command);
    let local = command.args(args.clone()).args(paths).output()?;

    if local.status.success() {
        return Ok(());
    }

    let mut verified_targets = Vec::with_capacity(paths.len());

    for path in paths {
        verified_targets.push(verified_elevated_chown_target(path, recursive)?);
    }

    let chown = verified_tool(&chown)?;
    let mut command = pkexec().ok_or_else(|| io::Error::other("Polkit unavailable"))?;
    let elevated = command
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

#[cfg(test)]
mod tests;
