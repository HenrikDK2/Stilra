//! `lock --watch`: starts the lock screen on logind's requests.
//!
//! Triggers: `loginctl lock-session` (logind's `Lock` signal) and suspend
//! (`PrepareForSleep`). The watcher releases logind's delay descriptor after
//! the lock screen's first acknowledged commit and takes it again after resume.

use std::{
    error::Error,
    io::{BufRead, BufReader, Read, Write},
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::UnixStream,
    },
    process::{Command, Stdio},
    sync::{Arc, Mutex},
};

use stilra_dbus::{Connection, Kind, Message, NameWatch, Value};
use stilra_wlclient::Poll;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const TOKEN_BUS: u64 = 1;
const TOKEN_CHILD: u64 = 2;
const LOGIN: &str = "org.freedesktop.login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
const PATH: &str = "/org/freedesktop/login1";

/// How the watcher is configured (`lock { sleep = on|off }`).
pub struct Options {
    pub lock_on_sleep: bool,
}

/// Whether the lock screen process runs and has sent its first frame.
#[derive(Default)]
struct Screen {
    running: bool,
    drawn: bool,
}

struct Watcher {
    options: Options,
    screen: Arc<Mutex<Screen>>,
    wake: UnixStream,
    inhibitor: Option<Arc<OwnedFd>>,
    pending_inhibitor: Option<u32>,
    session_query: Option<u32>,
    session: Option<String>,
    sleeping: bool,
}

impl Watcher {
    /// Starts the lock screen unless one runs.
    fn lock(&mut self) -> Result<()> {
        let Ok(mut state) = self.screen.lock() else {
            return Ok(());
        };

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

            let _ = child.wait();
            set(&screen, |state| *state = Screen::default());
            let _ = wake.write_all(&[1]);
        });

        Ok(())
    }

    fn handle(&mut self, bus: &mut Connection, message: Message) -> Result<()> {
        if self.session_query.is_some()
            && message.reply_serial == self.session_query
            && message.kind == Kind::Return
            && let [Value::Path(path)] = message.body.as_slice()
        {
            self.session = Some(path.clone());
        }

        if self.pending_inhibitor.is_some() && self.pending_inhibitor == message.reply_serial {
            self.pending_inhibitor = None;

            if message.kind == Kind::Return
                && let [Value::Fd(index)] = message.body.as_slice()
            {
                self.inhibitor = message.fds.get(*index as usize).cloned();
            }

            self.release_sleep();
        }

        if message.kind != Kind::Signal {
            return Ok(());
        }

        match (message.interface.as_deref(), message.member.as_deref()) {
            (Some("org.freedesktop.login1.Session"), Some("Lock"))
                if self.session.is_some() && message.path == self.session =>
            {
                self.try_lock()
            }

            (Some(MANAGER), Some("PrepareForSleep")) if message.path.as_deref() == Some(PATH) => {
                match message.body.first() {
                    Some(Value::Bool(true)) if self.options.lock_on_sleep => {
                        self.sleeping = true;
                        self.try_lock();
                        self.release_sleep();
                    }
                    Some(Value::Bool(false)) => {
                        self.sleeping = false;
                        self.hold_sleep(bus)?;
                    }
                    _ => {}
                }
            }
            _ => {}
        }

        Ok(())
    }

    fn try_lock(&mut self) {
        if let Err(error) = self.lock() {
            eprintln!("lock: could not start lock screen: {error}");
        }
    }

    fn logind_changed(&mut self, bus: &mut Connection, owner: Option<&str>) -> Result<()> {
        self.inhibitor = None;
        self.pending_inhibitor = None;
        self.session = None;
        self.session_query = None;
        self.sleeping = false;

        if let Some(owner) = owner {
            self.session_query = Some(bus.send(Message::call(
                owner,
                PATH,
                MANAGER,
                "GetSessionByPID",
                vec![Value::U32(std::process::id())],
            ))?);
            self.hold_sleep(bus)?;
        }

        Ok(())
    }

    fn hold_sleep(&mut self, bus: &mut Connection) -> Result<()> {
        if self.options.lock_on_sleep
            && self.inhibitor.is_none()
            && self.pending_inhibitor.is_none()
        {
            let args = ["sleep", "lock", "Lock the screen before suspend", "delay"]
                .map(|arg| Value::String(arg.into()))
                .to_vec();
            self.pending_inhibitor =
                Some(bus.send(Message::call(LOGIN, PATH, MANAGER, "Inhibit", args))?);
        }

        Ok(())
    }

    /// Lets suspend proceed once the screen is locked.
    fn release_sleep(&mut self) {
        if self.sleeping && self.screen.lock().is_ok_and(|state| state.drawn) {
            self.inhibitor = None;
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
    let mut bus = Connection::system_with_fds()?;
    let mut owners = NameWatch::name(&mut bus, LOGIN)?;
    bus.add_match(concat!(
        "type='signal',sender='org.freedesktop.login1',",
        "interface='org.freedesktop.login1.Session',member='Lock'",
    ))?;
    bus.add_match(concat!(
        "type='signal',sender='org.freedesktop.login1',",
        "interface='org.freedesktop.login1.Manager',member='PrepareForSleep'",
    ))?;

    let (mut wake_reader, wake) = UnixStream::pair()?;
    let mut watcher = Watcher {
        options,
        screen: Arc::default(),
        wake,
        inhibitor: None,
        pending_inhibitor: None,
        session_query: None,
        session: None,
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
                    if let Some(change) = owners.handle(&mut bus, &message)? {
                        watcher.logind_changed(&mut bus, change.owner.as_deref())?;
                    }

                    if owners.owner(LOGIN).is_some()
                        && message.sender.as_deref() == owners.owner(LOGIN)
                    {
                        watcher.handle(&mut bus, message)?;
                    }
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
