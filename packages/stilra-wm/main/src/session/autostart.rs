use crate::capture::share::ShareActions as _;
use crate::handlers::shell::activation::ActivationState as _;
use crate::session::notice::SessionNoticeState as _;
use crate::state::State;
use crate::trace::Event;
use std::collections::BTreeSet;
use std::io;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::time::Duration;
use std::time::Instant;
use stilra_sys::event::Poll;
use stilra_sys::event::Timer;

pub const TOKEN: u64 = 11;
type Start = (String, Vec<String>);

/// Longest wait for the launcher, which bounds its own import at the same time.
const LAUNCHER_LIMIT: Duration = Duration::from_secs(10);

struct Pending {
    deadline: Instant,
    key: Start,
    silent: bool,
}

/// The launcher still imports the session's environment into D-Bus and systemd. A service
/// that an earlier program activates would start without the display.
struct Launcher {
    link: UnixStream,
    limit: Instant,
}

impl Launcher {
    /// It answered, or it is gone: then nobody will.
    fn done(&self) -> bool {
        use std::io::Read;

        !matches!((&self.link).read(&mut [0; 1]), Err(error) if error.kind() == io::ErrorKind::WouldBlock)
    }
}

pub struct Autostart {
    launcher: Option<Launcher>,
    scale: u32,
    timer: Timer,
    attempted: BTreeSet<Start>,
    pending: Vec<Pending>,
}

impl Autostart {
    pub fn new(poll: &Poll, scale: u32) -> io::Result<Self> {
        let timer = Timer::registered(poll, TOKEN)?;

        Ok(Self {
            launcher: None,
            scale,
            timer,
            attempted: Default::default(),
            pending: Vec::new(),
        })
    }

    /// Holds every start back until the launcher answers on `link`, if there is one.
    pub fn wait_for(&mut self, link: Option<UnixStream>, poll: &Poll) -> io::Result<()> {
        let Some(link) = link else { return Ok(()) };
        link.set_nonblocking(true)?;
        poll.watch(link.as_fd(), TOKEN)?;
        self.launcher = Some(Launcher {
            link,
            limit: Instant::now() + LAUNCHER_LIMIT / self.scale,
        });
        self.arm(None)
    }

    /// When the timer has to fire next.
    fn next(&self) -> Option<Instant> {
        match &self.launcher {
            Some(launcher) => Some(launcher.limit),
            None => self.pending.first().map(|start| start.deadline),
        }
    }

    pub fn configure(&mut self, state: &State) -> io::Result<()> {
        if state.session.greeter {
            return Ok(());
        }

        let armed = self.next();
        let now = Instant::now();
        let mut pending = Vec::new();

        for app in &state.style.apps {
            let Some(words) = &app.start else { continue };
            let key = (app.pattern.clone(), words.clone());

            if !self.attempted.contains(&key) {
                // perf-ok: small bounded `pending`; linear scan beats building an index
                let deadline = self
                    // perf-ok: small bounded `pending`; linear scan beats building an index
                    .pending
                    .iter()
                    .find(|start| start.key == key)
                    .map_or(now + app.delay / self.scale, |start| start.deadline);
                pending.push(Pending {
                    deadline,
                    key,
                    silent: app.silent,
                });
            }
        }

        // perf-ok: stable sort keeps configured order among starts with the same deadline.
        pending.sort_by_key(|start| start.deadline);
        self.pending = pending;

        self.arm(armed)
    }

    pub fn fired(&mut self, state: &mut State, socket: &str) -> io::Result<()> {
        let expired = self.timer.expired()?;

        if let Some(launcher) = &self.launcher {
            if !expired && !launcher.done() {
                return Ok(());
            }

            if expired {
                stilra_log::warn!("startup", "autostart: the session launcher did not answer");
            }

            state.sync.poll.unwatch(launcher.link.as_fd())?;
            self.launcher = None;
            self.timer.set(0)?;
        } else if !expired {
            return Ok(());
        }

        let now = Instant::now();
        let due = self.pending.partition_point(|start| start.deadline <= now);

        for Pending { key, silent, .. } in self.pending.drain(..due) {
            if !silent {
                state.pass_activation_token();
            }

            match state.session.programs.start(&key.1, socket, Some(&key.0)) {
                Ok(pid) => {
                    state.trace.push(Event::Number("autostart", pid.into()));
                    state.share_scope_request(pid, &key.0);
                }
                Err(e) => {
                    let message = if e.kind() == io::ErrorKind::NotFound {
                        format!("'{}' was not found", key.1[0])
                    } else {
                        format!("Could not start '{}': {e}", key.1[0])
                    };
                    state.show_notice(&message);
                }
            }

            self.attempted.insert(key);
        }

        self.arm(None)
    }

    fn arm(&self, armed: Option<Instant>) -> io::Result<()> {
        let next = self.next();

        if next == armed {
            return Ok(());
        }

        self.timer.set(next.map_or(0, |time| {
            time.saturating_duration_since(Instant::now())
                .as_nanos()
                .max(1) as u64
        }))
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    #[stilra_unit::test]
    fn a_silent_launcher_holds_programs_back_for_ten_seconds() {
        let poll = Poll::new().unwrap();
        let mut autostart = Autostart::new(&poll, 1).unwrap();
        let (link, _launcher) = UnixStream::pair().unwrap();
        let before = Instant::now();
        autostart.wait_for(Some(link), &poll).unwrap();

        let limit = autostart.next().unwrap();
        assert!(limit >= before + Duration::from_secs(10));
        assert!(limit <= Instant::now() + Duration::from_secs(10));
    }
}
