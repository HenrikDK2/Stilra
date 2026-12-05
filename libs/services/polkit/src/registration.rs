use crate::{SERVICE, authority::registration};
use std::{collections::VecDeque, env, io, os::fd::AsFd};
use stilra_dbus::{Connection, Kind, Message, Proxy, Value, owner_changed_rule};
use stilra_sys::event::{Poll, Timer};

const BUS_NAME: &str = "org.freedesktop.DBus";
const LOGIN: &str = "org.freedesktop.login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";

/// Keeps messages received beside a synchronous setup reply for later dispatch.
///
/// ```no_run
/// # fn example() -> std::io::Result<()> {
/// use stilra_dbus::Connection;
/// use stilra_polkit_agent::registration::Registration;
/// let mut bus = Connection::system()?;
/// if let Some(mut agent) = Registration::open(&mut bus)? {
///     // Run the agent on this connection, starting with queued messages.
///     agent.close(&mut bus)?;
/// }
/// # Ok(())
/// # }
/// ```
pub struct Registration {
    pub owner: String,
    login: String,
    session: String,
    pub pending: VecDeque<Message>,
}

impl Registration {
    /// Open the default system bus and register before returning queued calls.
    pub fn connect() -> io::Result<Option<(Connection, Self)>> {
        let Ok(mut bus) = Connection::system() else {
            return Ok(None);
        };

        Ok(Self::open(&mut bus)?.map(|registration| (bus, registration)))
    }

    pub fn open(bus: &mut Connection) -> io::Result<Option<Self>> {
        let mut pending = VecDeque::new();
        bus.add_match(&owner_changed_rule(SERVICE))?;
        let Some(owner) = unique_owner(bus, SERVICE, &mut pending)? else {
            return Ok(None);
        };

        let Some(login) = unique_owner(bus, LOGIN, &mut pending)? else {
            return Ok(None);
        };

        Proxy::new("", MANAGER).watch_signal(bus, "SessionRemoved", Some(&login))?;
        let session_path = Message::call(
            &login,
            "/org/freedesktop/login1",
            MANAGER,
            "GetSessionByPID",
            vec![Value::U32(std::process::id())],
        );
        let result = call(bus, session_path, &login, &mut pending)?;
        let [Value::Path(path)] = result.body.as_slice() else {
            return Ok(None);
        };

        let request = Message::call(
            &login,
            path,
            "org.freedesktop.DBus.Properties",
            "Get",
            vec![
                Value::String("org.freedesktop.login1.Session".into()),
                Value::String("Id".into()),
            ],
        );
        let result = call(bus, request, &login, &mut pending)?;
        let [Value::Variant(id)] = result.body.as_slice() else {
            return Ok(None);
        };

        let Value::String(session) = &**id else {
            return Ok(None);
        };

        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(|key| env::var(key).ok())
            .find(|s| !s.is_empty())
            .unwrap_or_else(|| "C".into());
        let reply = call(
            bus,
            registration(&owner, session, Some(&locale)),
            &owner,
            &mut pending,
        )?;

        if reply.kind != Kind::Return {
            eprintln!("stilra-polkit: session agent registration declined");
            return Ok(None);
        }

        Ok(Some(Self {
            owner,
            login,
            session: session.clone(),
            pending,
        }))
    }

    pub fn close(&mut self, bus: &mut Connection) -> io::Result<()> {
        call(
            bus,
            registration(&self.owner, &self.session, None),
            &self.owner,
            &mut self.pending,
        )?;
        Ok(())
    }

    pub fn ending(&self, msg: &Message) -> bool {
        if msg.kind != Kind::Signal {
            return false;
        }

        match (
            msg.sender.as_deref(),
            msg.member.as_deref(),
            msg.body.as_slice(),
        ) {
            (
                Some(BUS_NAME),
                Some("NameOwnerChanged"),
                [Value::String(name), Value::String(old), _],
            ) => name == SERVICE && old == &self.owner,
            (Some(sender), Some("SessionRemoved"), [Value::String(id), _]) => {
                sender == self.login && id == &self.session
            }
            _ => false,
        }
    }
}

fn unique_owner(
    bus: &mut Connection,
    name: &str,
    pending: &mut VecDeque<Message>,
) -> io::Result<Option<String>> {
    let request = Message::bus("GetNameOwner", vec![Value::String(name.into())]);
    let response = call(bus, request, BUS_NAME, pending)?;

    match response.body.as_slice() {
        [Value::String(name)] if response.kind == Kind::Return && name.starts_with(':') => {
            Ok(Some(name.clone()))
        }
        _ => Ok(None),
    }
}

fn call(
    bus: &mut Connection,
    request: Message,
    expected: &str,
    pending: &mut VecDeque<Message>,
) -> io::Result<Message> {
    let serial = bus.send(request)?;
    let poll = Poll::new()?;
    let timer = Timer::new()?;
    timer.set(3_000_000_000)?;
    poll.watch(timer.as_fd(), 2)?;

    loop {
        bus.flush()?;
        pending.extend(bus.poll_read()?);

        if let Some(index) = pending.iter().position(|msg| {
            msg.reply_serial == Some(serial)
                && (msg.sender.as_deref() == Some(expected)
                    || (msg.sender.as_deref() == Some(BUS_NAME) && msg.kind == Kind::Error))
                && matches!(msg.kind, Kind::Return | Kind::Error)
        }) {
            return Ok(pending.remove(index).unwrap());
        }
        poll.watch_service(bus.as_fd(), 1, true, bus.wants_write(), false)?;

        if poll.wait()? == 2 {
            return Err(io::ErrorKind::TimedOut.into());
        }
    }
}
