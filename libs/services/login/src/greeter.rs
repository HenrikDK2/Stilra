//! Optional private notification from the sign-in client to its compositor.
//! No authentication data, account details or session arguments cross this pipe.

use std::{
    io::{self, Read, Write},
    process::{Command, ExitStatus},
};
use stilra_sys::inherit;

const CHANNEL: &str = "STILRA_GREETER_HANDOFF_FD";
const STILRA: u8 = 1;
const SHOWN: u8 = 2;

/// How the accepted sign-in left the screen: its final frame was presented, or the
/// greeter stopped waiting for it and its last frame is unknown.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Ending {
    TimedOut,
    Shown,
}

/// The compositor owns the reader and passes the writer only to its greeter.
pub struct Handoff(io::PipeReader);

impl Handoff {
    pub fn attach(command: &mut Command, enabled: bool) -> io::Result<Option<Self>> {
        command.env_remove(CHANNEL);
        if !enabled {
            return Ok(None);
        }

        let (reader, writer) = io::pipe()?;
        inherit::nonblocking(&reader)?;
        let number = inherit::descriptor(command, writer)?;
        command.env(CHANNEL, number.to_string());
        Ok(Some(Self(reader)))
    }

    /// Check once after reaping the child. Never wait for a missing signal.
    pub fn accepted(mut self, status: ExitStatus) -> Option<Ending> {
        let mut bytes = [0; 3];
        let read = self.0.read(&mut bytes).ok();
        match (status.success(), read, bytes) {
            (true, Some(1), [STILRA, ..]) => Some(Ending::TimedOut),
            (true, Some(2), [STILRA, SHOWN, _]) => Some(Ending::Shown),
            _ => None,
        }
    }
}

/// Open before starting the greeter event loop, then consume once on success.
pub struct Notification(std::fs::File);

impl Notification {
    pub fn inherited() -> Option<Self> {
        let number = std::env::var(CHANNEL).ok()?.parse().ok()?;
        inherit::pipe_writer(number).map(Self)
    }

    /// One write, so the compositor reads both bytes or neither.
    pub fn started_stilra(mut self, ending: Ending) {
        let _ = match ending {
            Ending::TimedOut => self.0.write_all(&[STILRA]),
            Ending::Shown => self.0.write_all(&[STILRA, SHOWN]),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, os::unix::process::ExitStatusExt};

    #[test]
    fn only_a_confirmed_exit_can_request_handoff() {
        const CHILD: &str = "STILRA_PRIVATE_HANDOFF_TEST";
        if let Ok(case) = env::var(CHILD) {
            if case == "disabled" {
                assert!(env::var_os(CHANNEL).is_none());
                return;
            }
            let notification = Notification::inherited().unwrap();
            assert!(Notification::inherited().is_none());
            if case == "shown" {
                notification.started_stilra(Ending::Shown);
            } else if case != "silent" {
                notification.started_stilra(Ending::TimedOut);
            }
            if case == "failed" {
                std::process::exit(1);
            }
            return;
        }
        for case in ["disabled", "silent", "failed", "accepted", "shown"] {
            let mut command = Command::new(env::current_exe().unwrap());
            command
                .env_clear()
                .env(CHILD, case)
                .env(CHANNEL, "99")
                .arg("--exact")
                .arg("greeter::tests::only_a_confirmed_exit_can_request_handoff");
            let handoff = Handoff::attach(&mut command, case != "disabled").unwrap();
            assert_eq!(handoff.is_some(), case != "disabled");
            let status = command.status().unwrap();
            assert_eq!(status.code(), Some(i32::from(case == "failed")));
            let expected = match case {
                "accepted" => Some(Ending::TimedOut),
                "shown" => Some(Ending::Shown),
                _ => None,
            };
            assert_eq!(handoff.and_then(|reader| reader.accepted(status)), expected);
        }
    }

    #[test]
    fn malformed_or_open_silent_pipe_cannot_request_handoff() {
        let malformed: [&[u8]; 6] = [
            &[],
            &[0],
            &[SHOWN],
            &[STILRA, STILRA],
            &[SHOWN, STILRA],
            &[STILRA, SHOWN, 0],
        ];
        for payload in malformed {
            let (reader, mut writer) = io::pipe().unwrap();
            inherit::nonblocking(&reader).unwrap();
            writer.write_all(payload).unwrap();
            assert_eq!(Handoff(reader).accepted(ExitStatus::from_raw(0)), None);
        }
        // A failed exit never hands off, even after the Shown signal.
        let (reader, mut writer) = io::pipe().unwrap();
        inherit::nonblocking(&reader).unwrap();
        writer.write_all(&[STILRA, SHOWN]).unwrap();
        assert_eq!(Handoff(reader).accepted(ExitStatus::from_raw(256)), None);
    }
}
