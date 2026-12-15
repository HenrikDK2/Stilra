//! Optional private notification from the sign-in client to its compositor.
//! No authentication data, account details or session arguments cross this pipe.

use std::{
    io::{self, Read, Write},
    process::{Command, ExitStatus},
};
use stilra_sys::inherit;

const CHANNEL: &str = "STILRA_GREETER_HANDOFF_FD";
const STILRA: u8 = 1;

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
    pub fn accepted(mut self, status: ExitStatus) -> bool {
        let mut bytes = [0; 2];
        status.success() && matches!(self.0.read(&mut bytes), Ok(1)) && bytes[0] == STILRA
    }
}

/// Open before starting the greeter event loop, then consume once on success.
pub struct Notification(std::fs::File);

impl Notification {
    pub fn inherited() -> Option<Self> {
        let number = std::env::var(CHANNEL).ok()?.parse().ok()?;
        inherit::pipe_writer(number).map(Self)
    }

    pub fn started_stilra(mut self) {
        let _ = self.0.write_all(&[STILRA]);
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
            if case != "silent" {
                notification.started_stilra();
            }
            if case == "failed" {
                std::process::exit(1);
            }
            return;
        }
        for case in ["disabled", "silent", "failed", "accepted"] {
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
            assert_eq!(
                handoff.is_some_and(|reader| reader.accepted(status)),
                case == "accepted"
            );
        }
    }

    #[test]
    fn malformed_or_open_silent_pipe_cannot_request_handoff() {
        for payload in [&[][..], &[0], &[STILRA, STILRA]] {
            let (reader, mut writer) = io::pipe().unwrap();
            inherit::nonblocking(&reader).unwrap();
            writer.write_all(payload).unwrap();
            assert!(!Handoff(reader).accepted(ExitStatus::from_raw(0)));
        }
    }
}
