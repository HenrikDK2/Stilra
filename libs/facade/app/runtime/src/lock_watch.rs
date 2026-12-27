//! `lock --watch`: starts the lock screen on logind's requests.
//!
//! Triggers: `loginctl lock-session` (logind's `Lock` signal) and suspend
//! (`PrepareForSleep`). The watcher releases logind's delay descriptor once the
//! lock screen prints `drawn`, its first acknowledged commit after the
//! compositor's presentation-backed `locked`, and takes it again after resume.

use std::{
    io::{BufRead, BufReader, Read, Write},
    os::{fd::AsFd, unix::net::UnixStream},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use stilra_dbus::{Connection, Message};
use stilra_login::{SessionControl, SessionEvent};
use stilra_wlclient_transport::Poll;

type Result<T> = std::io::Result<T>;

const TOKEN_BUS: u64 = 1;
const TOKEN_CHILD: u64 = 2;
const TOKEN_STATUS: u64 = 3;

mod status;

/// Exit status of `lock` when another client already holds the session lock.
pub const ALREADY_LOCKED: i32 = 2;

/// How the watcher is configured (`lock { sleep = on|off }`).
///
/// ```no_run
/// # fn example() -> std::io::Result<()> {
/// stilra_app_runtime::lock_watch::Options { lock_on_sleep: true }.run()
/// # }
/// ```
pub struct Options {
    pub lock_on_sleep: bool,
}

/// Only a managed lock delegates readiness and recovery to the compositor.
#[derive(Default, Debug, PartialEq, Eq)]
enum Supervision {
    #[default]
    Standalone,
    Watching,
    Managed,
}

/// Whether the lock screen process runs and has sent its first frame.
#[derive(Default)]
struct Screen {
    running: bool,
    supervision: Supervision,
    generation: u64,
    drawn: bool,
    /// When the child was refused because another client holds the lock.
    refused_at: Option<Instant>,
    /// A request is pending until accepted by the compositor or completed locally.
    wanted: bool,
    /// Crashes and failed spawns since the request.
    failures: u32,
}

/// Failures after which the watcher stops respawning (about ten minutes).
const MAX_FAILURES: u32 = 20;

/// How long a refused watcher waits for the compositor's presentation-backed
/// `D` before releasing logind's delay anyway (logind's default maximum is 5 s).
const REFUSED_GRACE: Duration = Duration::from_secs(2);

/// What follows a lock screen that exited or failed to start.
#[derive(Debug, PartialEq)]
enum Retry {
    /// Unlocked normally, or too many failures.
    Stop,
    After(Duration),
}

/// Fail closed: only a clean exit (successful unlock) ends the request; anything else is
/// retried with exponential backoff (0.5 s doubling to 30 s).
fn after_exit(clean: bool, failures: u32) -> Retry {
    if clean || failures >= MAX_FAILURES {
        return Retry::Stop;
    }

    let millis = 500u64 << failures.saturating_sub(1).min(6);

    Retry::After(Duration::from_millis(millis.min(30_000)))
}

impl Screen {
    fn child_drawn(&mut self, generation: u64) {
        if self.generation == generation && self.supervision != Supervision::Managed && self.running
        {
            self.drawn = true;
        }
    }

    fn release_delay(&self, sleeping: bool) -> bool {
        sleeping
            && (self.drawn
                || self
                    .refused_at
                    .is_some_and(|at| at.elapsed() >= REFUSED_GRACE))
    }

    /// Time left before a refused lock's grace period ends.
    fn refused_remaining(&self) -> Option<Duration> {
        self.refused_at
            .map(|at| REFUSED_GRACE.saturating_sub(at.elapsed()))
    }

    /// The child was refused because another client already holds the lock:
    /// nothing is retried. Suspend waits for the compositor's presentation-backed
    /// `D`, or at most `REFUSED_GRACE`, so the other client's locked frame is
    /// shown before the delay is released and suspend is never blocked for long.
    fn refused(&mut self) {
        self.running = false;
        self.wanted = false;
        self.failures = 0;
        if self.supervision != Supervision::Managed {
            self.drawn = false;
            self.refused_at = Some(Instant::now());
        }
    }

    fn ended(&mut self, clean: bool) -> Retry {
        self.running = false;
        if self.supervision != Supervision::Standalone && !self.wanted {
            return Retry::Stop;
        }
        self.drawn = false;
        self.refused_at = None;
        self.failures += u32::from(!clean);
        let retry = after_exit(clean, self.failures);

        if retry == Retry::Stop {
            self.wanted = false;
        }
        retry
    }
}

struct Watcher {
    options: Options,
    screen: Arc<Mutex<Screen>>,
    wake: UnixStream,
    session: SessionControl,
    sleeping: bool,
}

impl Watcher {
    /// Starts the lock screen unless one runs.
    fn lock(&mut self, fresh: bool) -> Result<()> {
        let Ok(mut state) = self.screen.lock() else {
            return Ok(());
        };

        if state.supervision == Supervision::Managed {
            return Ok(());
        }

        if fresh {
            state.failures = 0;
        }

        state.wanted = true;

        if state.running {
            return Ok(());
        }

        let mut wake = self.wake.try_clone()?;
        let mut command = Command::new(std::env::current_exe()?);
        stilra_sys::event::restore_signals_in_child(&mut command);
        let mut child = command
            .env_remove("STILRA_LOCK_STATUS")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()?;
        let stdout = child.stdout.take().map(BufReader::new);
        let screen = self.screen.clone();

        let generation = state.generation;
        state.running = true;
        state.drawn = false;
        state.refused_at = None;
        drop(state);

        std::thread::spawn(move || {
            for line in stdout
                .into_iter()
                .flat_map(BufRead::lines)
                .map_while(|l| l.ok())
            {
                if line == "drawn" {
                    set(&screen, |state| state.child_drawn(generation));
                    let _ = wake.write_all(&[1]);
                }
            }

            let status = child.wait().ok();
            let clean = status.is_some_and(|status| status.success());
            let refused = status.and_then(|status| status.code()) == Some(ALREADY_LOCKED);
            let mut retry = Retry::Stop;
            let mut grace = None;

            set(&screen, |state| {
                if state.generation != generation {
                } else if refused {
                    state.refused();
                    grace = state.refused_remaining();
                } else {
                    retry = state.ended(clean);
                }
            });

            if let Retry::After(delay) = retry {
                stilra_log::warn!("app", "lock: screen exited abnormally; restarting");
                std::thread::sleep(delay);
            }

            let _ = wake.write_all(&[1]);

            // Re-check the sleep delay once the grace period ends.
            if let Some(grace) = grace {
                std::thread::sleep(grace);
                let _ = wake.write_all(&[1]);
            }
        });

        Ok(())
    }

    fn handle(&mut self, bus: &mut Connection, mut message: Message) -> Result<()> {
        match self.session.dispatch(bus, &mut message)? {
            Some(SessionEvent::OwnerChanged | SessionEvent::PreparingForSleep(false)) => {
                self.sleeping = false;
            }
            Some(SessionEvent::Lock) => self.try_lock(),
            Some(SessionEvent::PreparingForSleep(true)) if self.options.lock_on_sleep => {
                self.sleeping = true;
                self.try_lock();
                self.release_sleep();
            }
            Some(SessionEvent::DelayChanged) => self.release_sleep(),
            _ => {}
        }

        Ok(())
    }

    fn try_lock(&mut self) {
        self.start(true);
    }

    /// A previous screen died or failed to start while a lock is still wanted.
    fn retry_lock(&mut self) {
        let wanted = self.screen.lock().is_ok_and(|s| s.wanted && !s.running);

        if wanted {
            self.start(false);
        }
    }

    fn start(&mut self, fresh: bool) {
        let Err(error) = self.lock(fresh) else {
            return;
        };

        stilra_log::warn!("app", "lock: could not start lock screen: {error}");
        let mut failures = 0;
        set(&self.screen, |state| {
            state.failures += 1;
            failures = state.failures;
        });

        // Fail closed: keep trying while the lock is wanted.
        let Retry::After(delay) = after_exit(false, failures) else {
            set(&self.screen, |state| state.wanted = false);
            return;
        };

        if let Ok(mut wake) = self.wake.try_clone() {
            std::thread::spawn(move || {
                std::thread::sleep(delay);
                let _ = wake.write_all(&[1]);
            });
        }
    }

    /// Lets suspend proceed once the screen is locked.
    fn release_sleep(&mut self) {
        if self
            .screen
            .lock()
            .is_ok_and(|state| state.release_delay(self.sleeping))
        {
            self.session.release_delay();
        }
    }
}

fn set(screen: &Mutex<Screen>, change: impl FnOnce(&mut Screen)) {
    if let Ok(mut state) = screen.lock() {
        change(&mut state);
    }
}

/// Watches logind until the bus goes away.
impl Options {
    /// Launch the current executable with no arguments on session lock requests.
    pub fn run(self) -> Result<()> {
        let options = self;
        let mut bus = Connection::system_with_fds()?;
        let session = SessionControl::builder()
            .watch_lock(true)
            .sleep_delay(options.lock_on_sleep)
            .attach(&mut bus)?;

        let (mut wake_reader, wake) = UnixStream::pair()?;
        let mut status = status::channel()?;
        let mut watcher = Watcher {
            options,
            screen: Arc::new(Mutex::new(Screen {
                supervision: if status.is_some() {
                    Supervision::Watching
                } else {
                    Supervision::Standalone
                },
                ..Screen::default()
            })),
            wake,
            session,
            sleeping: false,
        };

        let poll = Poll::new()?;

        poll.watch(bus.as_fd(), TOKEN_BUS)?;
        poll.watch(wake_reader.as_fd(), TOKEN_CHILD)?;
        if let Some(channel) = &status {
            poll.watch(channel.as_fd(), TOKEN_STATUS)?;
        }

        loop {
            bus.flush()?;
            poll.interest(bus.as_fd(), TOKEN_BUS, true, bus.wants_write())?;

            let token = poll.wait()?;
            if let Some(channel) = &mut status {
                match status::receive(channel, &watcher.screen) {
                    Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(()), // compositor closed stdin: logout
                    result => result?,
                }
                watcher.release_sleep();
            }
            match token {
                TOKEN_STATUS => {}
                TOKEN_BUS => {
                    for message in bus.poll_read()? {
                        watcher.handle(&mut bus, message)?;
                    }
                }
                _ => {
                    let mut byte = [0];
                    wake_reader.read_exact(&mut byte)?;
                    watcher.retry_lock();
                    watcher.release_sleep();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
