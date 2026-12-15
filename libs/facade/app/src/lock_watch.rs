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
    time::Duration,
};

use stilra_dbus::{Connection, Message};
use stilra_login::{SessionControl, SessionEvent};
use stilra_wlclient::Poll;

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
/// stilra_app::lock_watch::Options { lock_on_sleep: true }.run()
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
    /// A request is pending until accepted by the compositor or completed locally.
    wanted: bool,
    /// Crashes and failed spawns since the request.
    failures: u32,
}

/// Failures after which the watcher stops respawning (about ten minutes).
const MAX_FAILURES: u32 = 20;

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
        sleeping && self.drawn
    }

    /// The child was refused because another client already holds the lock:
    /// the session is locked, so nothing is retried and suspend may proceed.
    fn refused(&mut self) {
        self.running = false;
        self.wanted = false;
        self.failures = 0;
        self.drawn = self.supervision != Supervision::Managed;
    }

    fn ended(&mut self, clean: bool) -> Retry {
        self.running = false;
        if self.supervision != Supervision::Standalone && !self.wanted {
            return Retry::Stop;
        }
        self.drawn = false;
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
        let mut child = Command::new(std::env::current_exe()?)
            .env_remove("STILRA_LOCK_STATUS")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()?;
        let stdout = child.stdout.take().map(BufReader::new);
        let screen = self.screen.clone();

        let generation = state.generation;
        state.running = true;
        state.drawn = false;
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

            set(&screen, |state| {
                if state.generation != generation {
                } else if refused {
                    state.refused();
                } else {
                    retry = state.ended(clean);
                }
            });

            if let Retry::After(delay) = retry {
                stilra_log::warn!("app", "lock: screen exited abnormally; restarting");
                std::thread::sleep(delay);
            }

            let _ = wake.write_all(&[1]);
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
                status::receive(channel, &watcher.screen)?;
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
mod tests {
    use super::{Retry, Screen, Supervision, after_exit};
    use std::time::Duration;

    #[test]
    fn supervised_child_exit_cannot_restart_a_recovered_lock() {
        let mut screen = Screen {
            supervision: Supervision::Watching,
            running: true,
            wanted: false,
            drawn: true,
            ..Screen::default()
        };
        assert_eq!(screen.ended(false), Retry::Stop);
        assert!(
            screen.drawn,
            "replacement frame still releases the sleep delay"
        );
        assert!(!screen.wanted, "a late child exit must not relock");
    }

    #[test]
    fn crashed_lock_screen_is_respawned_with_backoff() {
        assert_eq!(after_exit(true, 0), Retry::Stop);
        assert_eq!(
            after_exit(false, 1),
            Retry::After(Duration::from_millis(500))
        );
        assert_eq!(
            after_exit(false, 2),
            Retry::After(Duration::from_millis(1000))
        );
        assert_eq!(after_exit(false, 19), Retry::After(Duration::from_secs(30)));
        assert_eq!(after_exit(false, 20), Retry::Stop);
    }
}
