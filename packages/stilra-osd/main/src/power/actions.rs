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
    stilra_sys::test_string!("OSD_LOCK").unwrap_or_else(|| LOCK_PROGRAM.into())
}

/// Starts the lock program; without one, asks logind to lock the session.
fn lock() -> io::Result<()> {
    let started = Command::new(lock_program()).stdin(Stdio::null()).spawn();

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
    use super::{LOCK_PROGRAM, lock_program};

    #[test]
    fn osd_lock_env_is_ignored_without_test_switches() {
        if std::env::var_os("STILRA_OSD_LOCK_CHILD").is_some() {
            let expected = if stilra_sys::test_string!("STILRA_OSD_LOCK_CHILD").is_some() {
                "/bin/evil-lock"
            } else {
                LOCK_PROGRAM
            };
            assert_eq!(lock_program(), expected);
            return;
        }

        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .env("STILRA_OSD_LOCK_CHILD", "1")
            .env("OSD_LOCK", "/bin/evil-lock")
            .args([
                "--exact",
                "power::actions::tests::osd_lock_env_is_ignored_without_test_switches",
                "--nocapture",
            ])
            .status()
            .unwrap();
        assert!(status.success());
    }
}
