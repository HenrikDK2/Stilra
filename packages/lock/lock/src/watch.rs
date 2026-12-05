//! `lock --watch`: starts the lock screen on logind's requests.
//!
//! Triggers: `loginctl lock-session` (logind's `Lock` signal) and suspend
//! (`PrepareForSleep`). Before suspend the watcher holds a delay inhibitor
//! through `systemd-inhibit`, because stilra-dbus cannot receive the file
//! descriptor `Inhibit` returns. It lets go once the lock screen reports
//! `locked`, and takes it again after resume.

use std::{
    error::Error,
    io::{BufRead, BufReader, Read, Write},
    os::{fd::AsFd, unix::net::UnixStream},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Mutex},
};

use stilra_dbus::{Connection, Message, Value};
use stilra_wlclient::Poll;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const TOKEN_BUS: u64 = 1;
const TOKEN_CHILD: u64 = 2;

/// How the watcher is configured (`lock { sleep = on|off }`).
pub struct Options {
    pub lock_on_sleep: bool,
}

/// Whether the lock screen process runs, and whether it reached `locked`.
#[derive(Default)]
struct Screen {
    running: bool,
    locked: bool,
}

struct Watcher {
    options: Options,
    screen: Arc<Mutex<Screen>>,
    wake: UnixStream,
    /// Holding stdin open keeps `systemd-inhibit` (and the sleep delay) alive.
    inhibitor: Option<(Child, ChildStdin)>,
}

impl Watcher {
    /// Starts the lock screen unless one runs; its output tells when it is `locked`.
    fn lock(&mut self) -> Result<()> {
        let Ok(mut state) = self.screen.lock() else {
            return Ok(());
        };

        if state.running {
            return Ok(());
        }

        let mut child = Command::new(std::env::current_exe()?)
            .stdout(Stdio::piped())
            .spawn()?;
        let stdout = child.stdout.take().map(BufReader::new);
        let screen = self.screen.clone();
        let mut wake = self.wake.try_clone()?;

        state.running = true;
        state.locked = false;
        drop(state);

        std::thread::spawn(move || {
            for line in stdout
                .into_iter()
                .flat_map(BufRead::lines)
                .map_while(|l| l.ok())
            {
                if line == "locked" {
                    set(&screen, |state| state.locked = true);
                    let _ = wake.write_all(&[1]);
                }
            }

            let _ = child.wait();
            set(&screen, |state| *state = Screen::default());
            let _ = wake.write_all(&[1]);
        });

        Ok(())
    }

    fn handle(&mut self, message: &Message) -> Result<()> {
        match (message.interface.as_deref(), message.member.as_deref()) {
            (Some("org.freedesktop.login1.Session"), Some("Lock")) => self.lock()?,
            (Some("org.freedesktop.login1.Manager"), Some("PrepareForSleep")) => {
                match message.body.first() {
                    Some(Value::Bool(true)) if self.options.lock_on_sleep => self.lock()?,
                    Some(Value::Bool(false)) => self.hold_sleep(),
                    _ => {}
                }
            }
            _ => {}
        }

        Ok(())
    }

    /// Takes the sleep delay inhibitor; a missing `systemd-inhibit` leaves suspend undelayed.
    fn hold_sleep(&mut self) {
        if !self.options.lock_on_sleep || self.inhibitor.is_some() {
            return;
        }

        let child = Command::new("systemd-inhibit")
            .args(["--what=sleep", "--mode=delay", "--who=lock"])
            .args(["--why=Lock the screen before suspend", "cat"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn();

        if let Ok(mut child) = child
            && let Some(stdin) = child.stdin.take()
        {
            self.inhibitor = Some((child, stdin));
        }
    }

    /// Lets suspend proceed once the screen is locked.
    fn release_sleep(&mut self) {
        let locked = self.screen.lock().is_ok_and(|state| state.locked);

        if locked && let Some((mut child, stdin)) = self.inhibitor.take() {
            drop(stdin);
            let _ = child.wait();
        }
    }
}

fn set(screen: &Mutex<Screen>, change: impl FnOnce(&mut Screen)) {
    if let Ok(mut state) = screen.lock() {
        change(&mut state);
    }
}

/// Watches logind until the bus goes away.
pub fn run(options: Options) -> Result<()> {
    let mut bus = Connection::system()?;
    bus.add_match("type='signal',interface='org.freedesktop.login1.Session',member='Lock'")?;
    bus.add_match(
        "type='signal',interface='org.freedesktop.login1.Manager',member='PrepareForSleep'",
    )?;

    let (mut wake_reader, wake) = UnixStream::pair()?;
    let mut watcher = Watcher {
        options,
        screen: Arc::default(),
        wake,
        inhibitor: None,
    };

    let poll = Poll::new()?;

    poll.watch(bus.as_fd(), TOKEN_BUS)?;
    poll.watch(wake_reader.as_fd(), TOKEN_CHILD)?;
    watcher.hold_sleep();

    loop {
        bus.flush()?;

        match poll.wait()? {
            TOKEN_BUS => {
                for message in bus.poll_read()? {
                    watcher.handle(&message)?;
                }
            }
            _ => {
                let mut byte = [0];
                wake_reader.read_exact(&mut byte)?;
                watcher.release_sleep();
            }
        }
    }
}
