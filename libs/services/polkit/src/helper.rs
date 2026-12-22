use std::{
    io::{self, Read, Write},
    os::fd::{AsFd, BorrowedFd},
    path::PathBuf,
    process::{Child, ChildStdout, Command, Stdio},
};

use stilra_sys::{event::SignalWatch, inherit::nonblocking, secret::SecretInput};

pub enum Event {
    Prompt { text: String, visible: bool },
    Notice(String),
    Error(String),
    Success,
    Failure,
}

/// Owns the child from spawn through kill and wait, including partial setup.
pub struct Helper {
    child: Child,
    pending: Vec<u8>,
}

impl Helper {
    pub fn start(user: &str, cookie: &str, signals: &SignalWatch) -> io::Result<Self> {
        let path = stilra_sys::fixture_var!("STILRA_POLKIT_HELPER")
            .map(PathBuf::from)
            .or_else(|| {
                [
                    "/run/wrappers/bin",
                    "/usr/lib/polkit-1",
                    "/usr/libexec",
                    "/usr/libexec/polkit-1",
                    "/usr/lib/policykit-1",
                ]
                .iter()
                .map(|dir| PathBuf::from(dir).join("polkit-agent-helper-1"))
                .find(|path| path.is_file())
            })
            .filter(|path| path.is_absolute())
            .ok_or(io::ErrorKind::NotFound)?;
        Self::launch(Command::new(path), user, cookie, signals)
    }

    fn launch(
        mut command: Command,
        user: &str,
        cookie: &str,
        signals: &SignalWatch,
    ) -> io::Result<Self> {
        command
            .arg(user)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());

        signals.restore_in_child(&mut command);
        let mut helper = Self {
            child: command.spawn()?,
            pending: Vec::new(),
        };

        nonblocking(helper.output())?;

        let input = helper.child.stdin.as_mut().expect("stdin is piped");
        input.write_all(cookie.as_bytes())?;
        input.write_all(b"\n")?;

        Ok(helper)
    }

    fn output(&self) -> &ChildStdout {
        self.child.stdout.as_ref().expect("stdout is piped")
    }

    pub fn submit(&mut self, answer: &mut SecretInput) -> io::Result<()> {
        answer.submit(self.child.stdin.as_mut().expect("stdin is piped"))
    }

    pub fn read(&mut self) -> io::Result<Vec<Event>> {
        let mut events = Vec::new();
        let mut chunk = [0; 1024];

        loop {
            match self
                .child
                .stdout
                .as_mut()
                .expect("stdout is piped")
                .read(&mut chunk)
            {
                Ok(0) => {
                    events.push(Event::Failure);
                    break;
                }
                Ok(count) => self.pending.extend_from_slice(&chunk[..count]),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) => return Err(error),
            }

            // perf-ok: small bounded `pending`; linear scan beats building an index
            while let Some(end) = self.pending.iter().position(|byte| *byte == b'\n') {
                let line: Vec<_> = self.pending.drain(..=end).collect();
                let event = parse(&line[..end])?;
                let done = matches!(event, Event::Success | Event::Failure);
                events.push(event);

                if done {
                    return Ok(events);
                }
            }

            if self.pending.len() > 16384 {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }

        Ok(events)
    }
}

impl AsFd for Helper {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.output().as_fd()
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.child.stdin.take();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn parse(line: &[u8]) -> io::Result<Event> {
    match line {
        b"SUCCESS" => return Ok(Event::Success),
        b"FAILURE" => return Ok(Event::Failure),
        _ => {}
    }

    let space = line
        .iter()
        .position(|byte| *byte == b' ')
        .ok_or(io::ErrorKind::InvalidData)?;
    let text = unescape(&line[space + 1..])?;

    match &line[..space] {
        b"PAM_PROMPT_ECHO_OFF" => Ok(Event::Prompt {
            text,
            visible: false,
        }),
        b"PAM_PROMPT_ECHO_ON" => Ok(Event::Prompt {
            text,
            visible: true,
        }),
        b"PAM_ERROR_MSG" => Ok(Event::Error(text)),
        b"PAM_TEXT_INFO" => Ok(Event::Notice(text)),
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

fn unescape(input: &[u8]) -> io::Result<String> {
    let mut bytes = input.iter().copied().peekable();
    let mut output = Vec::with_capacity(input.len());

    while let Some(byte) = bytes.next() {
        if byte != b'\\' {
            output.push(byte);
            continue;
        }

        let escaped = bytes.next().ok_or(io::ErrorKind::InvalidData)?;
        output.push(match escaped {
            b'0'..=b'7' => {
                let mut value = u16::from(escaped - b'0');

                for _ in 0..2 {
                    let Some(digit) = bytes.next_if(|byte| matches!(byte, b'0'..=b'7')) else {
                        break;
                    };

                    value = value * 8 + u16::from(digit - b'0');
                }

                u8::try_from(value).map_err(|_| io::ErrorKind::InvalidData)?
            }
            b'n' => b'\n',
            b't' => b'\t',
            b'r' => b'\r',
            b'b' => 8,
            b'f' => 12,
            b'v' => 11,
            other => other,
        });
    }

    String::from_utf8(output).map_err(|_| io::ErrorKind::InvalidData.into())
}

#[cfg(test)]
mod tests {
    use super::{Event, Helper, SignalWatch};
    use std::{env, process::Command};

    #[test]
    fn challenge_uses_only_the_pipe_even_with_legacy_settings() {
        const OLD_SETTING: &str = "STILRA_POLKIT_COOKIE_MODE";
        if env::var(OLD_SETTING).as_deref() != Ok("argv") {
            let status = Command::new(env::current_exe().unwrap())
                .env(OLD_SETTING, "argv")
                .arg("challenge_uses_only_the_pipe_even_with_legacy_settings")
                .status()
                .unwrap();
            assert!(status.success());
            return;
        }

        let signals = SignalWatch::new().unwrap();
        for (script, supported) in [
            (
                r#"[ "$#" = 1 ] && [ "$1" = test ] && read -r line && [ "$line" = synthetic ] && echo SUCCESS"#,
                true,
            ),
            (
                r#"if [ "$#" = 2 ]; then echo SUCCESS; else read -r line; exit 1; fi"#,
                false,
            ),
        ] {
            let mut command = Command::new("/bin/sh");
            command.args(["-c", script, "helper"]);
            let mut helper = Helper::launch(command, "test", "synthetic", &signals).unwrap();
            helper.child.wait().unwrap();
            let events = helper.read().unwrap();
            if supported {
                assert!(matches!(events.as_slice(), [Event::Success]));
            } else {
                assert!(matches!(events.as_slice(), [Event::Failure]));
            }
        }
    }
}
