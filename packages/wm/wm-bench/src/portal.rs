//! ScreenCast portal client on stilra-dbus, like an app calling getDisplayMedia.
//!
//! Talks to the xdg-desktop-portal frontend over an explicit bus address (never the
//! environment's), so it can only reach the sandbox bus. Every wait blocks on socket
//! readiness with a deadline; nothing polls or sleeps.

use std::{
    collections::BTreeMap,
    io,
    os::fd::{AsFd, OwnedFd},
    sync::Arc,
};

use stilra_dbus::{Connection, Kind, Message, Value, owner_changed_rule};
use stilra_sys::event::{Poll, Timer};

pub const DESKTOP: &str = "org.freedesktop.portal.Desktop";
pub const DESKTOP_PATH: &str = "/org/freedesktop/portal/desktop";
const SCREENCAST: &str = "org.freedesktop.portal.ScreenCast";
const REQUEST: &str = "org.freedesktop.portal.Request";
const SESSION: &str = "org.freedesktop.portal.Session";
const DBUS: &str = "org.freedesktop.DBus";
const DBUS_PATH: &str = "/org/freedesktop/DBus";
/// `RequestName` flag: fail instead of queueing behind an owner.
#[cfg(test)]
const DO_NOT_QUEUE: u32 = 4;
#[cfg(test)]
const PRIMARY_OWNER: u32 = 1;

const MONITOR: u32 = 1;
const CURSOR_HIDDEN: u32 = 1;

/// Per-wait limit, scaled like the Python client by `JOURNEY_TIMEOUT_SCALE`.
pub fn timeout_ns() -> u64 {
    let scale = std::env::var("JOURNEY_TIMEOUT_SCALE")
        .ok()
        .and_then(|text| text.parse::<u64>().ok())
        .unwrap_or(1);

    10_000_000_000 * scale.max(1)
}

fn failure(text: String) -> io::Error {
    io::Error::other(text)
}

/// Unwraps the `a{sv}` results of a portal response into owned values.
fn results(value: &Value) -> io::Result<BTreeMap<String, Value>> {
    Ok(value
        .as_dict_sv()?
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value.clone()))
        .collect())
}

/// One fd-enabled connection to the sandbox bus.
pub struct Bus {
    connection: Connection,
    /// Unique name without ':' and with '.' -> '_', as request paths embed it.
    sender: String,
    tokens: u32,
    /// Messages read while waiting for another one, oldest first.
    pending: Vec<Message>,
}

impl Bus {
    /// Connects, negotiates descriptor passing and completes `Hello`.
    pub fn connect(address: &str) -> io::Result<Self> {
        let mut bus = Self {
            connection: Connection::connect_with_fds(address)?,
            sender: String::new(),
            tokens: 0,
            pending: Vec::new(),
        };

        // Hello always has serial 1; its reply carries the unique name.
        let hello = bus.receive(|message| message.reply_serial == Some(1))?;

        let Some(Value::String(name)) = hello.body.first() else {
            return Err(failure(format!("Hello reply {:?}", hello.body)));
        };

        bus.sender = name.trim_start_matches(':').replace('.', "_");

        Ok(bus)
    }

    /// Blocks until a message accepted by `matches` arrives; keeps the others.
    pub fn receive(&mut self, matches: impl Fn(&Message) -> bool) -> io::Result<Message> {
        const BUS: u64 = 1;
        const DEADLINE: u64 = 2;

        let poll = Poll::new()?;
        let timer = Timer::registered(&poll, DEADLINE)?;
        timer.set(timeout_ns())?;

        loop {
            if let Some(index) = self.pending.iter().position(&matches) {
                return Ok(self.pending.remove(index));
            }

            self.connection.flush()?;
            let wants_write = self.connection.wants_write();
            poll.watch_service(self.connection.as_fd(), BUS, true, wants_write, false)?;

            if poll.wait()? == DEADLINE {
                return Err(io::ErrorKind::TimedOut.into());
            }

            self.pending.extend(self.connection.poll_read()?);
        }
    }

    /// Sends a call and returns its method return; an error reply fails.
    pub fn call(&mut self, message: Message) -> io::Result<Message> {
        let member = message.member.clone().unwrap_or_default();
        let serial = self.connection.send(message)?;
        let reply = self.receive(|message| message.reply_serial == Some(serial))?;

        if reply.kind == Kind::Error {
            return Err(failure(format!(
                "{member}: {:?} {:?}",
                reply.error_name, reply.body
            )));
        }

        Ok(reply)
    }

    /// Sends without waiting for an answer (replies to calls the bus routed to us).
    #[cfg(test)]
    pub fn send(&mut self, message: Message) -> io::Result<()> {
        self.connection.send(message).map(drop)
    }

    fn bus_call(&mut self, member: &str, body: Vec<Value>) -> io::Result<Message> {
        self.call(Message::bus(member, body))
    }

    /// Becomes primary owner of `name` or fails (`RequestName` with DO_NOT_QUEUE).
    #[cfg(test)]
    pub fn own(&mut self, name: &str) -> io::Result<()> {
        let body = vec![Value::String(name.into()), Value::U32(DO_NOT_QUEUE)];
        let reply = self.bus_call("RequestName", body)?;

        match reply.body.first() {
            Some(Value::U32(PRIMARY_OWNER)) => Ok(()),
            other => Err(failure(format!("could not own {name}: {other:?}"))),
        }
    }

    /// Blocks until `name` has an owner (NameOwnerChanged after one check, no polling).
    pub fn wait_owner(&mut self, name: &str) -> io::Result<()> {
        let rule = owner_changed_rule(name);
        self.bus_call("AddMatch", vec![Value::String(rule)])?;
        let present = self.bus_call("NameHasOwner", vec![Value::String(name.into())])?;

        if present.body.first() == Some(&Value::Bool(true)) {
            return Ok(());
        }

        loop {
            let signal = self.receive(|message| {
                message.kind == Kind::Signal
                    && message.path.as_deref() == Some(DBUS_PATH)
                    && message.interface.as_deref() == Some(DBUS)
                    && message.member.as_deref() == Some("NameOwnerChanged")
                    && message.body.first() == Some(&Value::String(name.into()))
            })?;

            if matches!(signal.body.get(2), Some(Value::String(owner)) if !owner.is_empty()) {
                return Ok(());
            }
        }
    }

    pub fn token(&mut self, prefix: &str) -> String {
        self.tokens += 1;

        format!("sharereal{prefix}{}", self.tokens)
    }

    /// Calls a ScreenCast method that answers through its Request's Response signal.
    pub fn request(
        &mut self,
        method: &str,
        mut args: Vec<Value>,
        mut options: Vec<(String, Value)>,
    ) -> io::Result<BTreeMap<String, Value>> {
        let token = self.token("r");
        let path = format!("{DESKTOP_PATH}/request/{}/{token}", self.sender);
        let rule = format!("type='signal',interface='{REQUEST}',member='Response',path='{path}'");
        self.bus_call("AddMatch", vec![Value::String(rule)])?;
        options.push(("handle_token".into(), Value::String(token)));
        args.push(Value::dict_sv(options));
        self.call(Message::call(
            DESKTOP,
            DESKTOP_PATH,
            SCREENCAST,
            method,
            args,
        ))?;

        let response = self.receive(|message| {
            message.kind == Kind::Signal
                && message.interface.as_deref() == Some(REQUEST)
                && message.member.as_deref() == Some("Response")
                && message.path.as_deref() == Some(path.as_str())
        })?;

        match response.body.as_slice() {
            [Value::U32(0), answer] => results(answer),
            [Value::U32(code), _] => Err(failure(format!("{method}: response {code}"))),
            body => Err(failure(format!("{method}: response body {body:?}"))),
        }
    }
}

/// One stream of a started cast: PipeWire node id and its `a{sv}` properties.
pub struct Stream {
    pub node: u32,
    pub properties: BTreeMap<String, Value>,
}

impl Stream {
    /// `pipewire-serial` when the frontend reports it, else the node id.
    pub fn serial(&self) -> u64 {
        match self.properties.get("pipewire-serial") {
            Some(Value::U64(serial)) => *serial,
            Some(Value::U32(serial)) => u64::from(*serial),
            _ => u64::from(self.node),
        }
    }

    /// The `size` property: the source in compositor coordinates.
    pub fn size(&self) -> Option<(i32, i32)> {
        match self.properties.get("size") {
            Some(Value::Struct(fields)) => match fields.as_slice() {
                [Value::I32(width), Value::I32(height)] => Some((*width, *height)),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn source_type(&self) -> Option<u32> {
        match self.properties.get("source_type") {
            Some(Value::U32(kind)) => Some(*kind),
            _ => None,
        }
    }
}

/// One ScreenCast session; the picker is answered by `WM_TEST_PORTAL_PICK` in wm-portal.
pub struct Cast {
    pub session: String,
}

impl Cast {
    pub fn create(bus: &mut Bus) -> io::Result<Self> {
        let token = bus.token("s");
        let options = vec![("session_handle_token".into(), Value::String(token))];
        let created = bus.request("CreateSession", vec![], options)?;

        match created.get("session_handle") {
            Some(Value::String(path) | Value::Path(path)) => Ok(Self {
                session: path.clone(),
            }),
            other => Err(failure(format!("CreateSession: session_handle {other:?}"))),
        }
    }

    /// SelectSources (one monitor, cursor hidden) and Start; returns the streams.
    pub fn start(&self, bus: &mut Bus) -> io::Result<Vec<Stream>> {
        let options = vec![
            ("types".into(), Value::U32(MONITOR)),
            ("cursor_mode".into(), Value::U32(CURSOR_HIDDEN)),
            ("multiple".into(), Value::Bool(false)),
        ];
        bus.request("SelectSources", vec![self.path()], options)?;
        let args = vec![self.path(), Value::String(String::new())];
        let started = bus.request("Start", args, vec![])?;

        let Some(Value::Array(_, streams)) = started.get("streams") else {
            return Err(failure(format!("Start: streams {started:?}")));
        };

        streams.iter().map(stream).collect()
    }

    /// A PipeWire fd limited to this session's nodes (the frontend's OpenPipeWireRemote).
    pub fn remote(&self, bus: &mut Bus) -> io::Result<OwnedFd> {
        let body = vec![self.path(), Value::dict_sv([])];
        let call = Message::call(
            DESKTOP,
            DESKTOP_PATH,
            SCREENCAST,
            "OpenPipeWireRemote",
            body,
        );
        let mut reply = bus.call(call)?;

        let [Value::Fd(index)] = reply.body.as_slice() else {
            return Err(failure(format!("OpenPipeWireRemote: {:?}", reply.body)));
        };

        let index = *index as usize;

        if index >= reply.fds.len() {
            return Err(failure("OpenPipeWireRemote: no descriptor attached".into()));
        }

        let fd = reply.fds.swap_remove(index);
        drop(reply);

        Arc::try_unwrap(fd).or_else(|shared| shared.try_clone())
    }

    pub fn close(&self, bus: &mut Bus) -> io::Result<()> {
        bus.call(Message::call(
            DESKTOP,
            &self.session,
            SESSION,
            "Close",
            vec![],
        ))
        .map(drop)
    }

    fn path(&self) -> Value {
        Value::Path(self.session.clone())
    }
}

fn stream(value: &Value) -> io::Result<Stream> {
    match value {
        Value::Struct(fields) => match fields.as_slice() {
            [Value::U32(node), properties] => Ok(Stream {
                node: *node,
                properties: results(properties)?,
            }),
            _ => Err(failure(format!("stream {fields:?}"))),
        },
        other => Err(failure(format!("stream {other:?}"))),
    }
}
