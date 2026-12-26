//! The harness side of the agent connection ([`crate::agent`] documents the wire format).

use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

/// One message from the agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Spawned { name: String, pid: u32 },
    Line { name: String, text: String },
    Exited { name: String, code: i32 },
    Signaled { name: String, signal: i32 },
    Killed { comm: String, count: usize },
    Failed { what: String, reason: String },
}

fn number<T: std::str::FromStr>(fields: &[&str], index: usize) -> Option<T> {
    fields.get(index)?.parse().ok()
}

impl Event {
    fn parse(line: &str) -> Option<Self> {
        let fields: Vec<&str> = line.split('\t').collect();
        let name = |index: usize| fields.get(index).map(|field| (*field).to_owned());

        Some(match *fields.first()? {
            "spawned" => Self::Spawned {
                name: name(1)?,
                pid: number(&fields, 2)?,
            },
            "line" => Self::Line {
                name: name(1)?,
                text: name(2).unwrap_or_default(),
            },
            "exited" => Self::Exited {
                name: name(1)?,
                code: number(&fields, 2)?,
            },
            "signaled" => Self::Signaled {
                name: name(1)?,
                signal: number(&fields, 2)?,
            },
            "killed" => Self::Killed {
                comm: name(1)?,
                count: number(&fields, 2)?,
            },
            "failed" => Self::Failed {
                what: name(1)?,
                reason: fields[2..].join("\t"),
            },
            _ => return None,
        })
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Spawned { name, .. }
            | Self::Line { name, .. }
            | Self::Exited { name, .. }
            | Self::Signaled { name, .. } => name,
            Self::Killed { comm, .. } => comm,
            Self::Failed { what, .. } => what,
        }
    }
}

/// How a process ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    Code(i32),
    Signal(i32),
}

pub struct Agent {
    stream: UnixStream,
    events: Receiver<Event>,
    /// Events read while waiting for another one, in arrival order.
    backlog: VecDeque<Event>,
}

impl Agent {
    pub fn connect(socket: &Path) -> io::Result<Self> {
        let stream = UnixStream::connect(socket)?;
        let reader = BufReader::new(stream.try_clone()?);
        let (sender, events) = mpsc::channel();
        let debug = std::env::var_os("JOURNEY_BOOT_DEBUG").is_some();
        thread::spawn(move || {
            for line in reader.lines() {
                let event = match line {
                    Ok(line) => {
                        if debug {
                            eprintln!("agent: {line}");
                        }

                        Event::parse(&line).unwrap_or_else(|| Event::Failed {
                            what: "protocol".into(),
                            reason: line,
                        })
                    }
                    Err(error) => Event::Failed {
                        what: "agent read".into(),
                        reason: error.to_string(),
                    },
                };

                if sender.send(event).is_err() {
                    break;
                }
            }
        });

        Ok(Self {
            stream,
            events,
            backlog: VecDeque::new(),
        })
    }

    fn request(&mut self, fields: &[&str]) -> io::Result<()> {
        if fields.iter().any(|field| field.contains(['\t', '\n'])) {
            return Err(io::Error::other(
                "agent fields must not contain tabs or newlines",
            ));
        }

        let mut line = fields.join("\t");
        line.push('\n');

        self.stream.write_all(line.as_bytes())
    }

    /// The first event `matches` accepts, within `timeout`; others stay queued.
    pub fn wait(
        &mut self,
        timeout: Duration,
        mut matches: impl FnMut(&Event) -> bool,
    ) -> io::Result<Event> {
        if let Some(index) = self.backlog.iter().position(&mut matches) {
            return Ok(self.backlog.remove(index).expect("index from position"));
        }

        let deadline = Instant::now() + timeout;

        loop {
            let left = deadline.saturating_duration_since(Instant::now());

            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }

            let event = match self.events.recv_timeout(left) {
                Ok(event) => event,
                Err(RecvTimeoutError::Timeout) => {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "agent event timed out",
                    ));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(io::Error::new(io::ErrorKind::BrokenPipe, "agent gone"));
                }
            };

            if let Event::Failed { what, reason } = &event {
                return Err(io::Error::other(format!("{what}: {reason}")));
            }
            if matches(&event) {
                return Ok(event);
            }

            self.backlog.push_back(event);
        }
    }

    /// Start `argv` as `name` with extra `env`; return its pid inside the sandbox.
    pub fn spawn(&mut self, name: &str, env: &[(&str, &str)], argv: &[&str]) -> io::Result<u32> {
        let pairs: Vec<String> = env
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect();
        let mut fields = vec!["spawn", name];
        fields.extend(pairs.iter().map(String::as_str));
        fields.push("--");
        fields.extend_from_slice(argv);
        self.request(&fields)?;

        match self.wait(Duration::from_secs(5), |event| {
            event.name() == name && matches!(event, Event::Spawned { .. } | Event::Failed { .. })
        })? {
            Event::Spawned { pid, .. } => {
                self.backlog.retain(|e| e.name() != name);
                Ok(pid)
            }
            other => Err(io::Error::other(format!("spawn {name}: {other:?}"))),
        }
    }

    /// The first stdout line of `name`.
    pub fn first_line(&mut self, name: &str, timeout: Duration) -> io::Result<String> {
        match self.wait(timeout, |event| {
            event.name() == name && !matches!(event, Event::Spawned { .. })
        })? {
            Event::Line { text, .. } => Ok(text),
            other => Err(io::Error::other(format!(
                "{name} printed nothing: {other:?}"
            ))),
        }
    }

    /// Wait for `name` to end.
    pub fn exit(&mut self, name: &str, timeout: Duration) -> io::Result<Exit> {
        match self.wait(timeout, |event| {
            event.name() == name && matches!(event, Event::Exited { .. } | Event::Signaled { .. })
        })? {
            Event::Exited { code, .. } => Ok(Exit::Code(code)),
            Event::Signaled { signal, .. } => Ok(Exit::Signal(signal)),
            _ => unreachable!("filtered above"),
        }
    }

    /// Signal every sandbox process named `comm`; return how many.
    pub fn kill(&mut self, signal: &str, comm: &str) -> io::Result<usize> {
        self.request(&["kill", signal, comm])?;

        match self.wait(
            Duration::from_secs(5),
            |event| matches!(event, Event::Killed { comm: name, .. } if name == comm),
        )? {
            Event::Killed { count, .. } => Ok(count),
            _ => unreachable!("filtered above"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Risk: a misparsed exit turns a crash into a clean exit and the pilot passes falsely.
    #[test]
    fn parses_exits_and_signals() {
        assert_eq!(
            Event::parse("signaled\tsession\t11"),
            Some(Event::Signaled {
                name: "session".into(),
                signal: 11
            })
        );
        assert_eq!(
            Event::parse("exited\tbus\t0"),
            Some(Event::Exited {
                name: "bus".into(),
                code: 0
            })
        );
        assert_eq!(Event::parse("spawned\tx\tnot-a-pid"), None);
    }
}

#[test]
fn respawn_discards_only_prior_generation_lines() {
    let (a, _b) = UnixStream::pair().unwrap();
    let (tx, events) = mpsc::channel();
    let mut agent = Agent {
        stream: a,
        events,
        backlog: VecDeque::new(),
    };
    for line in [
        "line\tsame\told",
        "line\tother\tkept",
        "exited\tsame\t0",
        "spawned\tsame\t2",
        "line\tsame\tnew",
    ] {
        tx.send(Event::parse(line).unwrap()).unwrap();
    }

    let limit = Duration::from_secs(2);
    agent.exit("same", limit).unwrap();
    agent.spawn("same", &[], &["true"]).unwrap();
    assert_eq!(agent.first_line("same", limit).unwrap(), "new");
    assert_eq!(agent.first_line("other", limit).unwrap(), "kept");
}
