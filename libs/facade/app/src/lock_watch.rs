//! `lock --watch`: starts the lock screen on logind's requests.
//!
//! Triggers: `loginctl lock-session` (logind's `Lock` signal) and suspend
//! (`PrepareForSleep`). The watcher releases logind's delay descriptor after
//! the lock screen's first acknowledged commit and takes it again after resume.

use std::{
    error::Error,
    io::{BufRead, BufReader, Read, Write},
    os::{fd::AsFd, unix::net::UnixStream},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};

use stilra_dbus::{Connection, Message};
use stilra_login::{SessionControl, SessionEvent};
use stilra_wlclient::Poll;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const TOKEN_BUS: u64 = 1;
const TOKEN_CHILD: u64 = 2;
/// How the watcher is configured (`lock { sleep = on|off }`).
///
/// ```no_run
/// # fn example() -> Result<(), Box<dyn std::error::Error>> {
/// stilra_app::lock_watch::Options { lock_on_sleep: true }.run()
/// # }
/// ```
pub struct Options {
    pub lock_on_sleep: bool,
}

/// Whether the lock screen process runs and has sent its first frame.
#[derive(Default)]
struct Screen {
    running: bool,
    drawn: bool,
    /// A lock was requested and no screen has exited cleanly (unlocked) since.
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

        if fresh {
            state.failures = 0;
        }

        state.wanted = true;

        if state.running {
            return Ok(());
        }

        let mut wake = self.wake.try_clone()?;
        let mut child = Command::new(std::env::current_exe()?)
            .stdout(Stdio::piped())
            .spawn()?;
        let stdout = child.stdout.take().map(BufReader::new);
        let screen = self.screen.clone();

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
                    set(&screen, |state| state.drawn = true);
                    let _ = wake.write_all(&[1]);
                }
            }

            let clean = child.wait().is_ok_and(|status| status.success());
            let mut retry = Retry::Stop;

            set(&screen, |state| {
                state.running = false;
                state.drawn = false;
                state.failures += u32::from(!clean);
                retry = after_exit(clean, state.failures);

                if retry == Retry::Stop {
                    state.wanted = false;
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
        if self.sleeping && self.screen.lock().is_ok_and(|state| state.drawn) {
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
        let mut watcher = Watcher {
            options,
            screen: Arc::default(),
            wake,
            session,
            sleeping: false,
        };

        let poll = Poll::new()?;

        poll.watch(bus.as_fd(), TOKEN_BUS)?;
        poll.watch(wake_reader.as_fd(), TOKEN_CHILD)?;

        loop {
            bus.flush()?;
            poll.interest(bus.as_fd(), TOKEN_BUS, true, bus.wants_write())?;

            match poll.wait()? {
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
    use super::{Retry, after_exit};
    use std::time::Duration;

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
