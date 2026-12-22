//! Native GVfs mount operations. Discovery runs on the Files worker; this
//! service only advances nonblocking D-Bus requests and authentication.

mod auth;
mod errors;
mod events;
mod protocol;

use std::{collections::VecDeque, io, path::PathBuf};

use files_ops::network::Location;
use stilra_dbus::{Connection, Message, Service, ServiceBus, Value};
use stilra_sys::{secret::SecretInput, time::monotonic_ns};

const DAEMON: &str = "org.gtk.vfs.Daemon";
const TRACKER: &str = "org.gtk.vfs.MountTracker";
const TRACKER_PATH: &str = "/org/gtk/vfs/mounttracker";
const OPERATION: &str = "org.gtk.vfs.MountOperation";
const BUS: &str = "org.freedesktop.DBus";
const CONNECT_NS: u64 = 30_000_000_000;
const AUTH_NS: u64 = 300_000_000_000;
const FUSE_NS: u64 = 3_000_000_000;
const RETRY_NS: u64 = 250_000_000;

pub(super) struct Prompt {
    flags: u32,
    pub default_user: String,
    pub default_domain: String,
}

impl Prompt {
    pub(super) fn new(flags: u32, default_user: String, default_domain: String) -> Self {
        Self {
            flags,
            default_user,
            default_domain,
        }
    }

    pub(super) fn username(&self) -> bool {
        self.flags & 2 != 0
    }

    pub(super) fn domain(&self) -> bool {
        self.flags & 4 != 0
    }

    pub(super) fn password(&self) -> bool {
        self.flags & 1 != 0
    }

    pub(super) fn anonymous(&self) -> bool {
        self.flags & 16 != 0
    }
}

pub(super) enum Answer {
    Credentials {
        username: String,
        domain: String,
        password: SecretInput,
    },
    Anonymous,
}

impl Drop for Answer {
    fn drop(&mut self) {
        if let Self::Credentials {
            username,
            domain,
            password,
        } = self
        {
            for value in [username, domain] {
                stilra_sys::secret::erase(&mut std::mem::take(value).into_bytes());
            }
            password.clear();
        }
    }
}

pub(super) enum Event {
    Authenticate {
        request: u64,
        challenge: u64,
        prompt: Prompt,
    },
    Ready {
        request: u64,
        location: Location,
        path: Option<PathBuf>,
    },
    Failed {
        request: u64,
        error: io::Error,
    },
}

enum Phase {
    FindOwner(u32),
    Activate(u32),
    Owner(u32),
    Mount(u32),
    Delay(u64),
    Resolve(u32),
}

impl Phase {
    fn label(&self) -> &'static str {
        match self {
            Self::FindOwner(_) | Self::Owner(_) => "owner",
            Self::Activate(_) => "activate",
            Self::Mount(_) => "mount",
            Self::Delay(_) | Self::Resolve(_) => "lookup",
        }
    }
}

fn trace(request: u64, phase: &'static str, status: &'static str) {
    stilra_log::debug!(
        "network",
        request = request,
        phase = phase,
        status = status,
        "GVfs request"
    );
}

struct Authentication {
    call: Message,
    prompt: Option<Prompt>,
    challenge: u64,
    verification: Option<u32>,
    flags: u32,
}

struct Active {
    request: u64,
    location: Location,
    callback: String,
    owner: Option<String>,
    sender: Option<String>,
    phase: Phase,
    deadline: u64,
    fuse_pending: bool,
    authentication: Option<Authentication>,
}

pub(super) struct MountService {
    active: Option<Active>,
    retired: VecDeque<String>,
    challenge: u64,
}

impl Service for MountService {
    type Event = Option<Event>;
    const BUS: ServiceBus = ServiceBus::Session;

    fn attach_bus(bus: &mut Connection) -> io::Result<Self> {
        bus.protect_credentials();
        bus.add_match(&format!(
            "type='signal',sender='{BUS}',interface='{BUS}',member='NameOwnerChanged',arg0='{DAEMON}'"
        ))?;
        Ok(Self {
            active: None,
            retired: VecDeque::new(),
            challenge: 0,
        })
    }

    fn on_message(
        &mut self,
        bus: &mut Connection,
        message: &mut Message,
    ) -> io::Result<Option<Event>> {
        self.message(bus, message)
    }
}

impl MountService {
    pub(super) fn open(
        &mut self,
        bus: &mut Connection,
        request: u64,
        location: Location,
    ) -> io::Result<()> {
        if let Some(active) = &self.active {
            self.cancel(bus, active.request)?;
        }
        let nonce = stilra_os::random::hex(16)?;
        let serial = bus.send(Message::bus(
            "GetNameOwner",
            vec![Value::String(DAEMON.into())],
        ))?;
        self.active = Some(Active {
            request,
            location,
            callback: format!("/org/stilra/Files/Network/{nonce}"),
            owner: None,
            sender: None,
            phase: Phase::FindOwner(serial),
            deadline: monotonic_ns().saturating_add(CONNECT_NS),
            fuse_pending: false,
            authentication: None,
        });
        trace(request, "owner", "requested");
        Ok(())
    }

    /// The mount in progress, for the steps that handle a reply to it.
    fn active(&mut self) -> &mut Active {
        self.active
            .as_mut()
            .expect("a reply matched the active mount")
    }

    pub(super) fn cancel(&mut self, bus: &mut Connection, request: u64) -> io::Result<()> {
        if self
            .active
            .as_ref()
            .is_some_and(|active| active.request == request)
        {
            let active = self.active.take().expect("checked above");
            trace(request, active.phase.label(), "cancelled");
            self.retire(bus, active)?;
        }
        Ok(())
    }

    fn retire(&mut self, bus: &mut Connection, active: Active) -> io::Result<()> {
        // GVfs can still request credentials after its client stops waiting.
        // Keep a bounded set of retired endpoints that always answer Abort.
        if self.retired.len() == 16 {
            self.retired.pop_front();
        }
        self.retired.push_back(active.callback);
        if let Some(authentication) = active.authentication {
            trace(active.request, "authentication", "cancelled");
            auth::abort(bus, &authentication.call)?;
        }
        Ok(())
    }

    pub(super) fn next_deadline(&self) -> Option<u64> {
        self.active.as_ref().map(|active| match active.phase {
            Phase::Delay(due) => due.min(active.deadline),
            _ => active.deadline,
        })
    }

    pub(super) fn expire(&mut self, bus: &mut Connection, now: u64) -> io::Result<Option<Event>> {
        let Some(active) = &mut self.active else {
            return Ok(None);
        };
        if now >= active.deadline {
            let error = if active.fuse_pending {
                errors::fuse_unavailable()
            } else {
                io::Error::new(
                    io::ErrorKind::TimedOut,
                    "The connection timed out. Check the server and network connection",
                )
            };
            return self.fail(bus, error);
        }
        if matches!(active.phase, Phase::Delay(due) if now >= due) {
            let owner = active.owner.as_deref().ok_or_else(protocol::unavailable)?;
            let serial = bus.send(protocol::tracker(
                owner,
                "LookupMount",
                vec![protocol::spec(&active.location)],
            ))?;
            active.phase = Phase::Resolve(serial);
            trace(active.request, "lookup", "requested");
        }
        Ok(None)
    }

    fn fail(&mut self, bus: &mut Connection, error: io::Error) -> io::Result<Option<Event>> {
        let Some(active) = self.active.take() else {
            return Ok(None);
        };
        let request = active.request;
        stilra_log::warn!(
            "network",
            request = request,
            phase = active.phase.label(),
            error_kind = error.kind(),
            reason = errors::reason(&error),
            gio_code = errors::gio_code(&error),
            "GVfs connection failed"
        );
        self.retire(bus, active)?;
        Ok(Some(Event::Failed { request, error }))
    }
}

#[cfg(test)]
mod tests;
