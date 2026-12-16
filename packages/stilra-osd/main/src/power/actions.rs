//! What each power menu item does once chosen.

use super::menu::Item;
use std::{
    io,
    process::{Command, Stdio},
};

use stilra_login::{PowerAction, RequestKind};

/// Program started by Lock; overridden by this environment variable.
const LOCK_PROGRAM: &str = "stilra-lock";
const LOCK_VARIABLE: &str = "OSD_LOCK";

/// Runs `item`. `compositor` is the process that serves the Wayland socket.
pub fn run(item: Item, compositor: Option<stilra_sys::peercred::PeerProcess>) -> io::Result<()> {
    match item {
        Item::Lock => lock(),
        Item::Logout => end_session(compositor),
        Item::Suspend => power(PowerAction::Suspend),
        Item::Reboot => power(PowerAction::Reboot),
        Item::PowerOff => power(PowerAction::PowerOff),
    }
}

fn power(action: PowerAction) -> io::Result<()> {
    RequestKind::Power {
        action,
        interactive: true,
    }
    .run()
}

/// Starts the lock program; without one, asks logind to lock the session.
fn lock() -> io::Result<()> {
    let program = std::env::var(LOCK_VARIABLE).unwrap_or_else(|_| LOCK_PROGRAM.into());
    let started = Command::new(program).stdin(Stdio::null()).spawn();

    match started {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => RequestKind::Lock.run(),
        Err(error) => Err(error),
    }
}

/// Logs out by asking the compositor to exit: it stops its clients and closes the session.
fn end_session(compositor: Option<stilra_sys::peercred::PeerProcess>) -> io::Result<()> {
    compositor
        .ok_or_else(|| io::Error::other("No process handle for the connected compositor"))?
        .terminate()
}
