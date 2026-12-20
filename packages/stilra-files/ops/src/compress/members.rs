//! Keep very large selections out of execve's argument block.
use super::Progress;
use std::{
    io::{self, BufWriter, Seek, Write},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::Command,
};

// Leave room for argv, the executable and inherited environment even on
// systems with the Linux minimum argument limit of 128 KiB.
const DIRECT_BYTES: usize = 64 * 1024;

pub(super) fn append(
    command: &mut Command,
    members: &[PathBuf],
    progress: &Progress,
) -> io::Result<()> {
    let size = members.iter().fold(0usize, |n, path| {
        n.saturating_add(path.as_os_str().len() + 1 + size_of::<usize>())
    });
    if size <= DIRECT_BYTES
        || Path::new(command.get_program()).file_name() != Some("bsdtar".as_ref())
    {
        command.arg("--").args(members);
        return Ok(());
    }

    // Never stage a list inside one of the trees being archived. A sealed
    // descriptor also leaves stdin available for an encrypted ZIP password.
    let mut file = stilra_sys::memory::anonymous_file()?;
    {
        let mut list = BufWriter::new(&mut file);
        for path in members {
            progress.checkpoint()?;
            list.write_all(path.as_os_str().as_bytes())?;
            list.write_all(&[0])?;
        }
        list.flush()?;
    }
    file.rewind()?;
    stilra_sys::memory::seal(&file)?;
    let fd = stilra_sys::inherit::descriptor(command, file)?;
    command
        .args(["--null", "-T"])
        .arg(format!("/proc/self/fd/{fd}"));
    Ok(())
}

#[cfg(test)]
mod tests;
