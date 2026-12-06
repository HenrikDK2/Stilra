//! NetworkManager's user agent and its Secret Service backing store.

mod profile;
mod registration;
mod requests;
mod store;

use self::{
    profile::{Fields, Profile, Secrets},
    store::{Operation, Store},
};

use crate::NM;
use std::{
    collections::VecDeque,
    io,
    os::fd::{AsFd, BorrowedFd},
};

use stilra_dbus::{Connection, Message, NameWatch};
use stilra_sys::event::{Poll, Timer};

const AGENT: &str = "org.freedesktop.NetworkManager.SecretAgent";
const MANAGER: &str = "org.freedesktop.NetworkManager.AgentManager";
const PATH: &str = "/org/freedesktop/NetworkManager/SecretAgent";
const MANAGER_PATH: &str = "/org/freedesktop/NetworkManager/AgentManager";
const NO_SECRETS: &str = "org.freedesktop.NetworkManager.SecretAgent.NoSecrets";
const AGENT_CANCELED: &str = "org.freedesktop.NetworkManager.SecretAgent.AgentCanceled";
const USER_CANCELED: &str = "org.freedesktop.NetworkManager.SecretAgent.UserCanceled";
const FAILED: &str = "org.freedesktop.NetworkManager.SecretAgent.Failed";
const INVALID: &str = "org.freedesktop.DBus.Error.InvalidArgs";
const ALLOW_INTERACTION: u32 = 1;
const REQUEST_NEW: u32 = 2;
const SYSTEM: u64 = 1;
const STORE: u64 = 2;
const TIMEOUT: u64 = 3;
const STOP: u64 = 4;
const KEYRING_TIMEOUT_NS: u64 = 30_000_000_000;

struct Get {
    path: String,
    setting: String,
    fields: Fields,
    interactive: bool,
    fresh: bool,
    values: Secrets,
    entered: Vec<String>,
}

enum Request {
    Get(Get),
    Change(Option<Operation>),
}

struct Job {
    call: Message,
    uuid: String,
    name: String,
    request: Request,
}

impl Job {
    fn matches(&self, path: &str, setting: &str) -> bool {
        matches!(&self.request, Request::Get(get) if get.path == path && get.setting == setting)
    }

    fn prompt(&self, id: u64) -> Option<Prompt<'_>> {
        let Request::Get(get) = &self.request else {
            return None;
        };

        Some(Prompt {
            id,
            connection: &self.name,
            field: get.fields.missing(&get.values)?,
        })
    }
}

/// One masked input requested by NetworkManager.
/// ```no_run
/// # fn example(agent: &stilra_network::secret_agent::SecretAgent) {
/// if let Some(prompt) = agent.prompt() {
///     println!("{} requires {}", prompt.connection, prompt.field);
/// }
/// # }
/// ```
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Prompt<'a> {
    /// Changes when a different request takes focus.
    pub id: u64,
    pub connection: &'a str,
    pub field: &'a str,
}

/// Owns the agent registration, asynchronous keyring work and pending requests.
/// The returned descriptor wakes for bus work and shutdown. Drive it from a UI
/// loop with [Self::dispatch] while a prompt is visible.
/// ```no_run
/// use stilra_network::secret_agent::SecretAgent;
/// # fn main() -> std::io::Result<()> {
/// let mut agent = SecretAgent::connect()?;
/// while agent.dispatch(true)? {
///     if agent.prompt().is_some() {
///         agent.answer(None)?;
///     }
/// }
/// # Ok(())
/// # }
/// ```
pub struct SecretAgent {
    bus: Connection,
    watch: NameWatch,
    owner: Option<String>,
    poll: Poll,
    timer: Timer,
    queue: VecDeque<Job>,
    active: Option<Job>,
    store: Option<Store>,
    prompt_id: u64,
}

impl SecretAgent {
    pub fn connect() -> io::Result<Self> {
        let mut bus = Connection::system()?;
        let watch = NameWatch::name(&mut bus, NM)?;
        let poll = Poll::new()?;
        let timer = Timer::registered(&poll, TIMEOUT)?;
        poll.watch_service(bus.as_fd(), SYSTEM, true, bus.wants_write(), false)?;

        Ok(Self {
            bus,
            watch,
            owner: None,
            poll,
            timer,
            queue: VecDeque::new(),
            active: None,
            store: None,
            prompt_id: 0,
        })
    }

    /// End dispatch when a parent lifetime pipe closes or a signal fd becomes readable.
    /// Keep the descriptor open while the agent is in use.
    pub fn watch_stop(&self, fd: BorrowedFd<'_>) -> io::Result<()> {
        self.poll.watch(fd, STOP)
    }

    /// Process ready work in receive order. Returns false on session teardown.
    pub fn dispatch(&mut self, wait: bool) -> io::Result<bool> {
        if wait && !self.event(self.poll.wait()?)? {
            return Ok(false);
        }

        while let Some(token) = self.poll.try_wait()? {
            if !self.event(token)? {
                return Ok(false);
            }
        }

        Ok(true)
    }

    pub fn prompt(&self) -> Option<Prompt<'_>> {
        if self.store.is_some() {
            return None;
        }

        self.active.as_ref()?.prompt(self.prompt_id)
    }

    /// Submit the focused field, or cancel the request with `None`.
    pub fn answer(&mut self, answer: Option<&str>) -> io::Result<()> {
        if self.prompt().is_none() {
            return Ok(());
        }

        let job = self.active.as_mut().unwrap();
        let Request::Get(get) = &mut job.request else {
            unreachable!();
        };

        match answer {
            Some(answer) if !answer.is_empty() && !answer.contains('\0') => {
                let key = get.fields.missing(&get.values).unwrap().to_owned();
                get.entered.push(key.clone());
                get.values.insert(key, answer.into());

                if get.fields.missing(&get.values).is_none() {
                    self.save_answer()?;
                }
            }
            Some(_) => (),
            None => self.finish_error(USER_CANCELED, "Canceled by user")?,
        }

        self.start_next()?;

        self.arm()
    }

    fn event(&mut self, token: u64) -> io::Result<bool> {
        match token {
            STOP => return Ok(false),
            SYSTEM => {
                self.bus.flush()?;

                for message in self.bus.poll_read()? {
                    self.message(message)?;
                }
            }
            STORE => {
                if let Some(store) = &mut self.store {
                    match store.ready() {
                        Ok(None) => (),
                        Ok(Some(values)) => self.storage_done(Some(values))?,
                        Err(_) => self.storage_done(None)?,
                    }
                }
            }
            TIMEOUT => {
                self.timer.consume_shared()?;
                self.storage_done(None)?;
            }
            _ => {}
        }

        self.start_next()?;
        self.arm()?;

        Ok(true)
    }

    fn arm(&self) -> io::Result<()> {
        self.poll.watch_service(
            self.bus.as_fd(),
            SYSTEM,
            true,
            self.bus.wants_write(),
            false,
        )?;

        if let Some(store) = &self.store {
            self.poll
                .watch_service(store.as_fd(), STORE, true, store.wants_write(), false)?;
        }

        Ok(())
    }
}

impl AsFd for SecretAgent {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.poll.as_fd()
    }
}

impl Drop for SecretAgent {
    fn drop(&mut self) {
        if let Some(owner) = &self.owner {
            let _ = self.bus.send(Message::call(
                owner,
                MANAGER_PATH,
                MANAGER,
                "Unregister",
                vec![],
            ));
        }
    }
}
