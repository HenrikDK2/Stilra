//! Bus name ownership: claiming a well-known name and following who owns other names.
//!
//! Both helpers are driven by the caller's loop: offer every incoming message to `handle`.
//! Neither reads the socket nor allocates outside its own bookkeeping.

use crate::{Connection, Kind, Message, Value};
use std::collections::HashMap;
use std::io;

const BUS_NAME: &str = "org.freedesktop.DBus";

/// `RequestName` flag: fail instead of waiting in the queue behind the current owner.
pub const DO_NOT_QUEUE: u32 = 4;

/// `RequestName` flag: let a later `REPLACE_EXISTING` request take the name over.
pub const ALLOW_REPLACEMENT: u32 = 1;

/// `RequestName` flag: take the name from a current owner that allows replacement.
pub const REPLACE_EXISTING: u32 = 2;

/// `RequestName` reply: not the owner, but waiting in the queue behind it.
const IN_QUEUE: u32 = 2;

/// `RequestName` replies that mean this connection owns the name: primary owner, already owner.
const OWNER_REPLIES: [u32; 2] = [1, 4];

/// What the bus decided about a name this connection asked for.
#[derive(Debug, PartialEq, Eq)]
pub enum Ownership {
    /// The connection owns the name now.
    Acquired,
    /// Another connection took the name over.
    Lost,
    /// The request failed: the name is taken, or the connection waits in its queue.
    Denied,
}

/// A well-known name requested on a connection, with the bus's answer once it arrives.
///
/// ```no_run
/// use stilra_dbus::{Connection, Ownership, own_name};
///
/// let mut bus = Connection::session().unwrap();
/// let mut name = own_name(&mut bus, "org.example.Service", 0).unwrap();
///
/// // For each message the bus delivers:
/// # let message = stilra_dbus::Message::bus("Hello", vec![]);
/// match name.handle(&message) {
///     Some(Ownership::Acquired) => println!("serving"),
///     Some(Ownership::Lost | Ownership::Denied) => println!("not serving"),
///     None => {}
/// }
/// ```
pub struct OwnedName {
    name: String,
    /// Serial of the `RequestName` call until its reply arrives.
    request: Option<u32>,
    owned: bool,
    queued: bool,
}

/// Requests `name` with `flags` (`0`, [`DO_NOT_QUEUE`], [`REPLACE_EXISTING`], ...). The answer
/// comes through [`OwnedName::handle`].
pub fn own_name(connection: &mut Connection, name: &str, flags: u32) -> io::Result<OwnedName> {
    let request = connection.request_name(name, flags)?;

    Ok(OwnedName {
        name: name.to_owned(),
        request: Some(request),
        owned: false,
        queued: false,
    })
}

impl OwnedName {
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// Whether the connection owns the name right now.
    pub fn owned(&self) -> bool {
        self.owned
    }

    /// Whether the request waits in the queue behind the current owner. A queued name reports
    /// [`Ownership::Denied`] once and [`Ownership::Acquired`] when the owner lets go.
    pub fn queued(&self) -> bool {
        self.queued
    }

    /// Consumes the request reply and the `NameAcquired` / `NameLost` signals for the name.
    /// Returns what changed; `None` for any other message or no change.
    pub fn handle(&mut self, message: &Message) -> Option<Ownership> {
        if from_bus(message) && self.request.is_some() && self.request == message.reply_serial {
            self.request = None;
            self.queued = matches!(message.body.as_slice(), [Value::U32(IN_QUEUE)]);

            return self.settle(matches!(
                message.body.as_slice(),
                [Value::U32(reply)] if OWNER_REPLIES.contains(reply)
            ));
        }

        let [Value::String(name)] = message.body.as_slice() else {
            return None;
        };

        if message.kind != Kind::Signal || !from_bus(message) || *name != self.name {
            return None;
        }

        match message.member.as_deref() {
            Some("NameAcquired") => self.settle(true),
            Some("NameLost") => self.settle(false),
            _ => None,
        }
    }

    /// Records the new state. A denied request is reported even when the name was not owned.
    fn settle(&mut self, owned: bool) -> Option<Ownership> {
        let was_owned = std::mem::replace(&mut self.owned, owned);

        if owned {
            self.queued = false;
        }

        match (was_owned, owned) {
            (false, true) => Some(Ownership::Acquired),
            (true, false) => Some(Ownership::Lost),
            (false, false) => Some(Ownership::Denied),
            (true, true) => None,
        }
    }
}

fn from_bus(message: &Message) -> bool {
    message.sender.as_deref() == Some(BUS_NAME)
}

/// Match rule for `NameOwnerChanged` signals about one bus name.
pub fn owner_changed_rule(name: &str) -> String {
    format!("type='signal',sender='{BUS_NAME}',member='NameOwnerChanged',arg0='{name}'")
}

/// One name changing hands, as seen by a [`NameWatch`].
#[derive(Debug, PartialEq, Eq)]
pub struct OwnerChange {
    pub name: String,
    /// Unique name that owned it before; `None` when it was unowned or unknown.
    pub previous: Option<String>,
    /// Unique name that owns it now; `None` when it left the bus.
    pub owner: Option<String>,
}

enum Scope {
    Name(String),
    /// Names that start with this prefix and a dot.
    Namespace(String),
}

impl Scope {
    fn covers(&self, name: &str) -> bool {
        match self {
            Scope::Name(exact) => name == exact,
            Scope::Namespace(prefix) => name
                .strip_prefix(prefix.as_str())
                .is_some_and(|rest| rest.starts_with('.')),
        }
    }
}

/// Follows the owner of one bus name, or of every name under a namespace.
///
/// The initial owners are looked up when the watch starts; later changes arrive as
/// `NameOwnerChanged`. Each change is reported once, whichever answer comes first.
///
/// ```no_run
/// use stilra_dbus::{Connection, NameWatch};
///
/// let mut bus = Connection::session().unwrap();
/// let mut players = NameWatch::namespace(&mut bus, "org.mpris.MediaPlayer2").unwrap();
///
/// // For each message the bus delivers:
/// # let message = stilra_dbus::Message::bus("Hello", vec![]);
/// if let Some(change) = players.handle(&mut bus, &message).unwrap() {
///     println!("{} is now owned by {:?}", change.name, change.owner);
/// }
/// ```
pub struct NameWatch {
    scope: Scope,
    owners: HashMap<String, String>,
    /// `GetNameOwner` calls in flight, by serial.
    lookups: HashMap<u32, String>,
    /// Serial of the `ListNames` call of a namespace watch.
    listing: Option<u32>,
}

impl NameWatch {
    /// Watches one name: subscribes, then asks for its current owner.
    pub fn name(connection: &mut Connection, name: &str) -> io::Result<Self> {
        connection.add_match(&owner_changed_rule(name))?;

        let mut watch = Self::new(Scope::Name(name.to_owned()));

        watch.look_up(connection, name)?;

        Ok(watch)
    }

    /// Watches every name below `prefix` (`org.mpris.MediaPlayer2` covers
    /// `org.mpris.MediaPlayer2.vlc`): subscribes, then lists the names already on the bus.
    pub fn namespace(connection: &mut Connection, prefix: &str) -> io::Result<Self> {
        let rule = format!(
            "type='signal',sender='{BUS_NAME}',interface='{BUS_NAME}',\
             member='NameOwnerChanged',arg0namespace='{prefix}'"
        );

        connection.add_match(&rule)?;

        let mut watch = Self::new(Scope::Namespace(prefix.to_owned()));

        watch.listing = Some(connection.send(Message::bus("ListNames", vec![]))?);

        Ok(watch)
    }

    fn new(scope: Scope) -> Self {
        Self {
            scope,
            owners: HashMap::new(),
            lookups: HashMap::new(),
            listing: None,
        }
    }

    /// Unique name that owns `name`, as far as the bus has told.
    pub fn owner(&self, name: &str) -> Option<&str> {
        self.owners.get(name).map(String::as_str)
    }

    /// Consumes the lookups' replies and the bus's `NameOwnerChanged` signals.
    /// Returns the change they imply; `None` for other messages, unwatched names and no change.
    /// Forged signals (sender other than the bus) are ignored.
    pub fn handle(
        &mut self,
        connection: &mut Connection,
        message: &Message,
    ) -> io::Result<Option<OwnerChange>> {
        match message.kind {
            Kind::Signal => Ok(self.signal(message)),
            Kind::Return | Kind::Error => self.reply(connection, message),
            Kind::Call => Ok(None),
        }
    }

    fn signal(&mut self, message: &Message) -> Option<OwnerChange> {
        let [Value::String(name), _, Value::String(owner)] = message.body.as_slice() else {
            return None;
        };

        if !from_bus(message)
            || message.interface.as_deref() != Some(BUS_NAME)
            || message.member.as_deref() != Some("NameOwnerChanged")
            || !self.scope.covers(name)
        {
            return None;
        }

        self.lookups.retain(|_, pending| pending != name);

        self.update(name, (!owner.is_empty()).then_some(owner.as_str()))
    }

    fn reply(
        &mut self,
        connection: &mut Connection,
        message: &Message,
    ) -> io::Result<Option<OwnerChange>> {
        if !from_bus(message) {
            return Ok(None);
        }

        let serial = message.reply_serial;

        if serial.is_some() && serial == self.listing {
            self.listing = None;

            if let (Kind::Return, [Value::Array(_, names)]) =
                (message.kind, message.body.as_slice())
            {
                self.look_up_unknown(connection, names)?;
            }

            return Ok(None);
        }

        let Some(name) = serial.and_then(|serial| self.lookups.remove(&serial)) else {
            return Ok(None);
        };

        // An error means the name has no owner yet.
        let owner = match (message.kind, message.body.as_slice()) {
            (Kind::Return, [Value::String(owner)]) => Some(owner.as_str()),
            _ => None,
        };

        Ok(self.update(&name, owner))
    }

    fn look_up_unknown(&mut self, connection: &mut Connection, names: &[Value]) -> io::Result<()> {
        for value in names {
            let Value::String(name) = value else {
                continue;
            };

            if self.scope.covers(name) && !self.owners.contains_key(name) {
                self.look_up(connection, name)?;
            }
        }

        Ok(())
    }

    fn look_up(&mut self, connection: &mut Connection, name: &str) -> io::Result<()> {
        let call = Message::bus("GetNameOwner", vec![Value::String(name.to_owned())]);
        let serial = connection.send(call)?;

        self.lookups.insert(serial, name.to_owned());

        Ok(())
    }

    fn update(&mut self, name: &str, owner: Option<&str>) -> Option<OwnerChange> {
        if self.owner(name) == owner {
            return None;
        }

        let previous = match owner {
            Some(owner) => self.owners.insert(name.to_owned(), owner.to_owned()),
            None => self.owners.remove(name),
        };

        Some(OwnerChange {
            name: name.to_owned(),
            previous,
            owner: owner.map(str::to_owned),
        })
    }
}
