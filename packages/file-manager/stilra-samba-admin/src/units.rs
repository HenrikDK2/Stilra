//! Samba and the guard run only while something is shared. The helper starts
//! them with the first share and stops them with the last; at boot their
//! units start only when the marker file exists.
use std::{fs, path::Path, process::Command};
use stilra_samba_admin::{DIRECTORY, Error};

const TARGET: &str = "stilra-share.target";
const GUARD: &str = "stilra-share-guard.service";
const SMBD: &str = "samba-smbd.service";

fn systemctl(args: &[&str]) -> Result<bool, Error> {
    let mut command: Command = crate::policy::command(option_env!("STILRA_SYSTEMCTL"))?;
    let status = command.args(args).status().map_err(|_| Error::Failed)?;
    Ok(status.success())
}

fn marker() -> std::path::PathBuf {
    Path::new(DIRECTORY).join("active")
}

pub(super) fn smbd_running() -> Result<bool, Error> {
    systemctl(&["is-active", "--quiet", SMBD])
}

/// After shares.conf changed. Stopping empties the firewall sets through the
/// guard's stop command.
pub(super) fn sync(shared: bool) -> Result<(), Error> {
    if shared {
        fs::write(marker(), b"").map_err(|_| Error::Failed)?;
        if !systemctl(&["start", TARGET])? {
            return Err(Error::Failed);
        }
        refresh_guard()
    } else {
        let stopped = systemctl(&["stop", TARGET, GUARD, SMBD])?;
        match fs::remove_file(marker()) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(Error::Failed),
        }
        stopped.then_some(()).ok_or(Error::Failed)
    }
}

/// Recompute networks and firewall sets now, if the guard runs.
pub(super) fn refresh_guard() -> Result<(), Error> {
    systemctl(&["try-reload-or-restart", GUARD])?
        .then_some(())
        .ok_or(Error::Failed)
}
