//! What each power menu item does once chosen.

use super::menu::Item;
use std::{
    io,
    process::{Command, Stdio},
};

use stilra_login::{PowerAction, RequestKind};

/// Program started by Lock; overridden only in test builds via `OSD_LOCK`.
const LOCK_PROGRAM: &str = "stilra-lock";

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

fn lock_program() -> String {
    lock_program_or(stilra_sys::test_string!("OSD_LOCK"))
}

fn lock_program_or(override_value: Option<String>) -> String {
    override_value.unwrap_or_else(|| LOCK_PROGRAM.into())
}

/// Starts the lock program; without one, asks logind to lock the session.
fn lock() -> io::Result<()> {
    let mut command = Command::new(lock_program());
    // Blocked signals would stay blocked in the lock screen and in all that it starts.
    stilra_sys::event::restore_signals_in_child(&mut command);
    let started = command.stdin(Stdio::null()).spawn();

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

#[cfg(test)]
mod tests {
    use super::{LOCK_PROGRAM, lock_program, lock_program_or};

    #[test]
    fn osd_lock_uses_default_without_override() {
        assert_eq!(lock_program_or(None), LOCK_PROGRAM);
        assert_eq!(
            lock_program_or(Some("/bin/custom-lock".into())),
            "/bin/custom-lock"
        );
        if !stilra_sys::test_switch::ENABLED {
            assert_eq!(lock_program(), LOCK_PROGRAM);
        }
    }
}
