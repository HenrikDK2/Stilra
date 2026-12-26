//! The signal mask a program is started with. A child inherits the mask of the thread that
//! starts it, so without this it would never see the signals its launcher reads by descriptor.

use std::{process::Command, sync::OnceLock};

use super::{SignalSet, restore_child_mask};

/// The mask before this process first blocked signals.
static ORIGINAL: OnceLock<SignalSet> = OnceLock::new();

pub(super) fn remember(previous: SignalSet) {
    ORIGINAL.get_or_init(|| previous);
}

/// Give `command`'s child the signal mask this process was started with. Unlike
/// [`Signals::restore_in_child`](super::Signals::restore_in_child) it needs no handle, so
/// any thread can use it.
///
/// ```
/// let mut command = std::process::Command::new("true");
/// stilra_sys_mapping::event::restore_signals_in_child(&mut command);
/// assert!(command.status().unwrap().success());
/// ```
pub fn restore_signals_in_child(command: &mut Command) {
    if let Some(mask) = ORIGINAL.get() {
        restore_child_mask(command, *mask);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{event::SignalWatch, inherit};
    use std::{io::Read, os::fd::OwnedFd, os::unix::net::UnixStream};

    /// `/proc/self/status` of a child: its blocked signals.
    fn status() -> Command {
        let mut command = Command::new("grep");
        command.args(["SigBlk", "/proc/self/status"]);
        command
    }

    #[test]
    fn started_programs_do_not_inherit_blocked_signals() {
        let _signals = SignalWatch::new().unwrap();
        let blocked = |command: &mut Command| {
            let text = String::from_utf8(command.output().unwrap().stdout).unwrap();
            u64::from_str_radix(text.trim_start_matches("SigBlk:").trim(), 16).unwrap()
        };
        let inherited = blocked(&mut status());
        assert_ne!(
            inherited, 0,
            "nothing is blocked, so this test proves nothing"
        );

        let mut plain = status();
        restore_signals_in_child(&mut plain);
        let own = blocked(&mut plain);
        assert_eq!(own & inherited, own);
        assert_ne!(own, inherited);

        let mut session = status();
        inherit::new_session(&mut session);
        assert_eq!(blocked(&mut session), own);

        for print in [
            printed(|command| inherit::spawn_bound(command).map(drop)),
            printed(|command| inherit::spawn_orphan(command, |_| {})),
        ] {
            assert_eq!(print, format!("SigBlk:\t{own:016x}\n"));
        }
    }

    /// What the child that `spawn` starts prints.
    fn printed(spawn: impl FnOnce(Command) -> std::io::Result<()>) -> String {
        let (mut read, write) = UnixStream::pair().unwrap();
        let mut command = status();
        command.stdout(OwnedFd::from(write));
        spawn(command).unwrap();
        let mut text = String::new();
        read.read_to_string(&mut text).unwrap();
        text
    }
}
