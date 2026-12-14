//! NetworkManager's user agent and its Secret Service backing store.

mod identity;
mod openvpn;
mod profile;
mod prompt;
pub use prompt::Prompt;
mod registration;
mod requests;
mod restart;
mod store;
pub use store::Exchange;

#[cfg(test)]
mod test_support;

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

use stilra_dbus::{Connection, Message, NameWatch, Value};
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
const ONLY_SYSTEM: u32 = 0x8000_0000;
const VPN_HINTS: u32 = 1;
const SYSTEM: u64 = 1;
const STORE: u64 = 2;
const TIMEOUT: u64 = 3;
const STOP: u64 = 4;
const DIALOG: u64 = 5;
const RESTART_TIMEOUT: u64 = 6;
const KEYRING_TIMEOUT_NS: u64 = 30_000_000_000;

struct Get {
    path: String,
    setting: String,
    original: registration::Context,
    fields: Fields,
    interactive: bool,
    fresh: bool,
    values: Secrets,
    flags: u32,
    hints: Vec<Value>,
    openvpn: Option<openvpn::OpenVpn>,
    challenge: Option<String>,
    identity: Option<String>,
    identity_update: Option<identity::Update>,
    saving: Option<Secrets>,
    error: Option<&'static str>,
    restart: Option<restart::Activation>,
}

enum Request {
    Get(Box<Get>),
    Change(Option<Operation>),
}

struct Job {
    calls: Vec<Message>,
    uuid: String,
    name: String,
    request: Request,
}

impl Job {
    fn matches(&self, path: &str, setting: &str) -> bool {
        matches!(&self.request, Request::Get(get) if get.path == path && get.setting == setting)
    }
}

/// Owns the agent registration, asynchronous keyring work and pending requests.
/// The returned descriptor wakes for bus work and shutdown. Drive it from a UI
/// loop with [Self::dispatch] while a prompt is visible.
/// ```no_run
/// use stilra_network::secret_agent::SecretAgent;
/// # fn example(factory: fn() -> std::io::Result<Box<dyn stilra_network::secret_agent::Exchange>>) -> std::io::Result<()> {
/// let mut agent = SecretAgent::connect(factory)?;
/// while agent.dispatch(true)? {
///     if agent.prompt().is_some() {
///         agent.cancel_prompt()?;
///     }
/// }
/// # Ok(())
/// # }
/// ```
pub struct SecretAgent {
    exchange: store::Factory,
    bus: Connection,
    watch: NameWatch,
    owner: Option<String>,
    registering: Option<u32>,
    poll: Poll,
    timer: Timer,
    queue: VecDeque<Job>,
    active: Option<Job>,
    store: Option<Store>,
    dialog: Option<openvpn::Dialog>,
    prompt_id: u64,
    restarts: Vec<restart::Restart>,
    vpn_cancels: Vec<restart::VpnCancel>,
    restart_timer: Timer,
}

impl SecretAgent {
    pub fn connect(exchange: store::Factory) -> io::Result<Self> {
        let mut bus = Connection::system()?;
        bus.protect_credentials();
        let watch = NameWatch::name(&mut bus, NM)?;
        let poll = Poll::new()?;
        let timer = Timer::registered(&poll, TIMEOUT)?;
        let restart_timer = Timer::registered(&poll, RESTART_TIMEOUT)?;
        poll.watch_service(bus.as_fd(), SYSTEM, true, bus.wants_write(), false)?;

        Ok(Self {
            exchange,
            bus,
            watch,
            owner: None,
            registering: None,
            poll,
            timer,
            queue: VecDeque::new(),
            active: None,
            store: None,
            dialog: None,
            prompt_id: 0,
            restarts: Vec::new(),
            vpn_cancels: Vec::new(),
            restart_timer,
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

    fn event(&mut self, token: u64) -> io::Result<bool> {
        match token {
            STOP => return Ok(false),
            SYSTEM => {
                self.bus.flush()?;

                let mut messages = self.bus.poll_read()?;
                let result = messages.iter_mut().try_for_each(|call| self.message(call));
                messages.iter_mut().for_each(Message::erase_body);
                result?;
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
            DIALOG => self.dialog_ready()?,
            RESTART_TIMEOUT => {
                self.restart_timer.consume_shared()?;
                self.expire_restarts()?;
            }
            TIMEOUT => {
                self.timer.consume_shared()?;

                if self.dialog.is_some() {
                    self.clear_dialog()?;
                    self.finish_error(NO_SECRETS, "OpenVPN authentication helper timed out")?;
                } else if self.store.is_some() {
                    self.storage_done(None)?;
                } else {
                    self.identity_timeout()?;
                }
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

        if let Some(dialog) = &self.dialog {
            self.poll
                .watch_service(dialog.as_fd(), DIALOG, true, false, false)?;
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
