//! What each power menu item does once chosen.

use super::menu::Item;
use crate::logind::{self, Transition};
use std::{
    io,
    process::{Command, Stdio},
};

/// Program started by Lock; overridden by this environment variable.
const LOCK_PROGRAM: &str = "lock";
const LOCK_VARIABLE: &str = "OSD_LOCK";

/// Runs `item`. `compositor` is the process that serves the Wayland socket.
pub fn run(item: Item, compositor: Option<u32>) -> io::Result<()> {
    match item {
        Item::Lock => lock(),
        Item::Logout => end_session(compositor),
        Item::Suspend => logind::power(Transition::Suspend),
        Item::Reboot => logind::power(Transition::Reboot),
        Item::PowerOff => logind::power(Transition::PowerOff),
    }
}

/// Starts the lock program; without one, asks logind to lock the session.
fn lock() -> io::Result<()> {
    let program = std::env::var(LOCK_VARIABLE).unwrap_or_else(|_| LOCK_PROGRAM.into());
    let started = Command::new(program)
        .stdin(Stdio::null())
        .spawn();

    match started {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => logind::lock_session(),
        Err(error) => Err(error),
    }
}

/// Logs out by asking the compositor to exit: it stops its clients and closes the session.
fn end_session(compositor: Option<u32>) -> io::Result<()> {
    let pid = compositor.ok_or_else(|| io::Error::other("compositor process unknown"))?;
    let status = Command::new("kill")
        .arg("-TERM")
        .arg(pid.to_string())
        .status()?;

    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other("kill failed"))
    }
}
