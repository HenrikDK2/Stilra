use crate::{SERVICE, authority::registration};
use std::{collections::VecDeque, env, io};
use stilra_dbus::{Connection, Kind, Message, Proxy, Value, owner_changed_rule};

const BUS_NAME: &str = "org.freedesktop.DBus";
const LOGIN: &str = "org.freedesktop.login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";

/// Why a registration ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// The login session is gone; the agent has no reason to continue.
    Session,
    /// The authority left or restarted; the agent registers with its next owner.
    Authority,
}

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
        bus.protect_credentials();

        Ok(Self::open(&mut bus)?.map(|registration| (bus, registration)))
    }

    pub fn open(bus: &mut Connection) -> io::Result<Option<Self>> {
        Self::open_with(bus, None)
    }

    /// Re-register on an existing bus connection without re-adding the
    /// `NameOwnerChanged` or unchanged `SessionRemoved` match rules.
    pub fn reopen(&self, bus: &mut Connection) -> io::Result<Option<Self>> {
        Self::open_with(bus, Some(&self.login))
    }

    fn open_with(bus: &mut Connection, previous_login: Option<&str>) -> io::Result<Option<Self>> {
        bus.protect_credentials();
        let mut pending = VecDeque::new();
        let owner_rule = owner_changed_rule(SERVICE);
        let added_owner = previous_login.is_none();
        if added_owner {
            bus.add_match(&owner_rule)?;
        }

        let mut added_session: Option<String> = None;
        let result = Self::register_inner(bus, previous_login, &mut pending, &mut added_session);

        match result {
            Ok(Some(registration)) => {
                if let Some(old_login) = previous_login
                    && old_login != registration.login
                    && let Err(error) = bus.remove_match(&session_removed_rule(old_login))
                {
                    eprintln!(
                        "stilra-polkit: failed to remove stale SessionRemoved match: {error}"
                    );
                }
                Ok(Some(registration))
            }
            other => {
                if let Some(rule) = added_session
                    && let Err(error) = bus.remove_match(&rule)
                {
                    eprintln!("stilra-polkit: failed to remove SessionRemoved match: {error}");
                }
                if added_owner && let Err(error) = bus.remove_match(&owner_rule) {
                    eprintln!("stilra-polkit: failed to remove NameOwnerChanged match: {error}");
                }
                other
            }
        }
    }

    fn register_inner(
        bus: &mut Connection,
        previous_login: Option<&str>,
        pending: &mut VecDeque<Message>,
        added_session: &mut Option<String>,
    ) -> io::Result<Option<Self>> {
        let Some(owner) = authority_owner(|request| call(bus, request, BUS_NAME, pending))? else {
            return Ok(None);
        };

        let Some(login) = unique_owner(bus, LOGIN, pending)? else {
            return Ok(None);
        };

        if previous_login != Some(login.as_str()) {
            let rule = session_removed_rule(&login);
            bus.add_match(&rule)?;
            *added_session = Some(rule);
        }

        let session_path = stilra_dbus::Proxy::new("/org/freedesktop/login1", MANAGER).call(
            &login,
            "GetSessionByPID",
            vec![Value::U32(std::process::id())],
        );
        let result = call(bus, session_path, &login, pending)?;
        let [Value::Path(path)] = result.body.as_slice() else {
            return Ok(None);
        };

        let request = Proxy::new(path, "org.freedesktop.login1.Session").get(&login, "Id");
        let result = call(bus, request, &login, pending)?;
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
            pending,
        )?;

        if reply.kind != Kind::Return {
            let name = reply.error_name.as_deref().unwrap_or("unknown error");

            let detail = match reply.body.first() {
                Some(Value::String(message)) => message.as_str(),
                _ => "no reason supplied",
            };

            stilra_log::warn!(
                "polkit",
                "stilra-polkit: session {session} agent registration declined: {name}: {detail}"
            );
            return Ok(None);
        }

        Ok(Some(Self {
            owner,
            login,
            session: session.clone(),
            pending: std::mem::take(pending),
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

    /// Classify a signal that ends this registration, if it is one.
    pub fn ending(&self, msg: &Message) -> Option<Ending> {
        if msg.kind != Kind::Signal {
            return None;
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
            ) => (name == SERVICE && old == &self.owner).then_some(Ending::Authority),
            (Some(sender), Some("SessionRemoved"), [Value::String(id), _]) => {
                (sender == self.login && id == &self.session).then_some(Ending::Session)
            }
            _ => None,
        }
    }
}

fn session_removed_rule(login: &str) -> String {
    format!("type='signal',sender='{login}',interface='{MANAGER}',member='SessionRemoved'")
}

fn authority_owner(
    mut request: impl FnMut(Message) -> io::Result<Message>,
) -> io::Result<Option<String>> {
    let lookup = || Message::bus("GetNameOwner", vec![Value::String(SERVICE.into())]);
    let response = request(lookup())?;
    if response.kind != Kind::Error
        || response.error_name.as_deref() != Some("org.freedesktop.DBus.Error.NameHasNoOwner")
    {
        return Ok(reply_owner(&response));
    }

    let activation = request(Message::bus(
        "StartServiceByName",
        vec![Value::String(SERVICE.into()), Value::U32(0)],
    ));
    let outcome = match &activation {
        Ok(reply) if reply.kind == Kind::Return && reply.body == [Value::U32(1)] => "started",
        Ok(reply) if reply.kind == Kind::Return && reply.body == [Value::U32(2)] => {
            "already_running"
        }
        Ok(reply)
            if reply.kind == Kind::Error
                && reply.error_name.as_deref()
                    == Some("org.freedesktop.DBus.Error.ServiceUnknown") =>
        {
            "not_installed"
        }
        Ok(_) => "not_started",
        Err(_) => "transport_error",
    };
    stilra_log::info!(
        "polkit",
        phase = "activation",
        outcome = outcome,
        error_kind = activation.as_ref().err().map(io::Error::kind),
        "Polkit authority activation attempted"
    );

    // Resolve once even after an activation error: another client may have
    // started the authority, or activation metadata may be unavailable.
    let owner = reply_owner(&request(lookup())?);
    if owner.is_none() {
        activation?;
    }
    Ok(owner)
}

fn unique_owner(
    bus: &mut Connection,
    name: &str,
    pending: &mut VecDeque<Message>,
) -> io::Result<Option<String>> {
    let request = Message::bus("GetNameOwner", vec![Value::String(name.into())]);
    let response = call(bus, request, BUS_NAME, pending)?;

    Ok(reply_owner(&response))
}

fn reply_owner(response: &Message) -> Option<String> {
    match response.body.as_slice() {
        [Value::String(name)] if response.kind == Kind::Return && name.starts_with(':') => {
            Some(name.clone())
        }
        _ => None,
    }
}

fn call(
    bus: &mut Connection,
    request: Message,
    expected: &str,
    pending: &mut VecDeque<Message>,
) -> io::Result<Message> {
    stilra_dbus::wait_reply(bus, request, 3_000_000_000, |serial, messages| {
        pending.extend(messages);
        let index = pending.iter().position(|msg| {
            msg.reply_serial == Some(serial)
                && (msg.sender.as_deref() == Some(expected)
                    || (msg.sender.as_deref() == Some(BUS_NAME) && msg.kind == Kind::Error))
                && matches!(msg.kind, Kind::Return | Kind::Error)
        })?;
        pending.remove(index)
    })
}

#[cfg(test)]
mod tests;
