//! Samba and the guard run only while something is shared. The helper starts
//! them with the first share and stops them with the last; at boot their
//! units start only when the marker file exists.
use std::{fs, path::Path, process::Command};
use stilra_samba_admin::{DIRECTORY, Error, runtime::Fault};

const TARGET: &str = "stilra-share.target";
const GUARD: &str = "stilra-share-guard.service";
const SMBD: &str = "samba-smbd.service";

fn systemctl(args: &[&str]) -> Result<bool, Error> {
    let mut command: Command = crate::tools::command(option_env!("STILRA_SYSTEMCTL"))?;
    let status = command.args(args).status().map_err(|_| Error::Failed)?;
    Ok(status.success())
}

fn marker() -> std::path::PathBuf {
    Path::new(DIRECTORY).join("active")
}

pub(super) fn smbd_running() -> Result<bool, Error> {
    systemctl(&["is-active", "--quiet", SMBD])
}

/// Ends every connection; people who still have a share connect again.
pub(super) fn restart_smbd() -> Result<(), Error> {
    systemctl(&["restart", SMBD])?
        .then_some(())
        .ok_or(Error::Failed)
}

pub(super) fn stop_smbd() -> Result<(), Error> {
    systemctl(&["stop", SMBD])?
        .then_some(())
        .ok_or(Error::Failed)
}

fn active(unit: &str) -> Result<bool, Error> {
    systemctl(&["is-active", "--quiet", unit])
}

/// Whether sharing runs or would start at boot.
pub(super) fn started() -> bool {
    marker().exists() || smbd_running().unwrap_or(true)
}

/// Atomic, root-owned, never through a symlink.
pub(super) fn write_marker() -> Result<(), Error> {
    stilra_os_api::AtomicWrite::new(marker())
        .mode(0o644)
        .write(b"")
        .map_err(|_| Error::Failed)
}

pub(super) fn remove_marker() -> Result<(), Error> {
    match fs::remove_file(marker()) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(Error::Failed),
    }
}

/// After shares.conf changed and the people were confirmed: marker, start,
/// then check both units stay up. Stopping empties the firewall sets through
/// the guard's stop command. Nothing here leaves the guard stopped while
/// shares are listed.
pub(super) fn sync(shared: bool) -> Result<(), Fault> {
    if shared {
        write_marker().map_err(|_| Fault::Units)?;
        if !systemctl(&["start", TARGET]).map_err(|_| Fault::Units)? {
            return Err(Fault::Units);
        }
        refresh_guard().map_err(|_| Fault::Units)?;
        if active(GUARD).unwrap_or(false) && active(SMBD).unwrap_or(false) {
            Ok(())
        } else {
            Err(Fault::Verify)
        }
    } else {
        let stopped = systemctl(&["stop", TARGET, GUARD, SMBD]).map_err(|_| Fault::Units)?;
        remove_marker().map_err(|_| Fault::Units)?;
        stopped.then_some(()).ok_or(Fault::Units)
    }
}

/// Recompute networks and firewall sets now, if the guard runs.
pub(super) fn refresh_guard() -> Result<(), Error> {
    systemctl(&["try-reload-or-restart", GUARD])?
        .then_some(())
        .ok_or(Error::Failed)
}
