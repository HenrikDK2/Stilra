//! Event-driven mirrors of D-Bus service objects.

mod objects;

use objects::entries;
pub use objects::{Objects, Properties};

use crate::{Connection, Kind, Message, NameWatch, Value};
use std::io;

pub const MANAGER: &str = "org.freedesktop.DBus.ObjectManager";
pub const PROPS: &str = "org.freedesktop.DBus.Properties";
const MAX_QUEUED_SIGNALS: usize = 4096;

#[cfg(test)]
mod tests;

/// One path touched by a snapshot or signal.
///
/// ```text
/// use stilra_dbus::object_manager::ObjectChange;
/// let change = ObjectChange::Removed("/adapter");
/// assert!(matches!(change, ObjectChange::Removed("/adapter")));
/// ```
pub enum ObjectChange<'a> {
    Added(&'a str),
    Removed(&'a str),
    Properties {
        path: &'a str,
        interface: &'a str,
        invalidated: bool,
    },
}

/// Configure a watch. By default the service implements ObjectManager at `/`.
///
/// ```no_run
/// use stilra_dbus::{Connection, object_manager::MirrorBuilder};
/// let mut bus = Connection::system()?;
/// let mirror = MirrorBuilder::new("org.freedesktop.UPower").properties_only().start(&mut bus)?;
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct MirrorBuilder<'a> {
    service: &'a str,
    root: Option<&'a str>,
    interfaces: Option<&'a [&'a str]>,
    anywhere: bool,
}

impl<'a> MirrorBuilder<'a> {
    pub fn new(service: &'a str) -> Self {
        Self {
            service,
            root: Some("/"),
            interfaces: None,
            anywhere: false,
        }
    }

    /// Like [`MirrorBuilder::filter_properties`], but property changes of those interfaces
    /// match at any path, for services whose objects are not all below the root.
    pub fn properties_anywhere(mut self, interfaces: &'a [&'a str]) -> Self {
        self.interfaces = Some(interfaces);
        self.anywhere = true;

        self
    }

    pub fn root(mut self, root: &'a str) -> Self {
        self.root = Some(root);
        self
    }

    /// Leave initial property reads to the caller.
    pub fn properties_only(mut self) -> Self {
        self.root = None;
        self
    }

    /// Subscribe to object changes at the manager root and property changes
    /// below it for these interfaces only.
    pub fn filter_properties(mut self, interfaces: &'a [&'a str]) -> Self {
        self.interfaces = Some(interfaces);
        self
    }

    pub fn start(self, bus: &mut Connection) -> io::Result<ObjectMirror> {
        let sender = format!("type='signal',sender='{}'", self.service);

        if let (Some(root), Some(interfaces)) = (self.root, self.interfaces) {
            bus.add_match(&format!("{sender},interface='{MANAGER}',path='{root}'"))?;

            let properties = if self.anywhere {
                format!("{sender},interface='{PROPS}'")
            } else {
                format!("{sender},path_namespace='{root}',interface='{PROPS}'")
            };

            for interface in interfaces {
                bus.add_match(&format!(
                    "{properties},member='PropertiesChanged',arg0='{interface}'"
                ))?;
            }
        } else {
            bus.add_match(&sender)?;
        }

        let watch = NameWatch::name(bus, self.service)?;

        Ok(ObjectMirror {
            watch,
            service: self.service.into(),
            root: self.root.map(str::to_owned),
            generation: 0,
            snapshot: None,
            queued: Vec::new(),
            objects: Objects::default(),
        })
    }
}

/// Tracks one owner and its object tree on the caller's connection.
///
/// ```no_run
/// use stilra_dbus::{Connection, object_manager::ObjectMirror};
/// let mut bus = Connection::system()?;
/// let mut mirror = ObjectMirror::watch(&mut bus, "org.bluez", "/")?;
/// for mut message in bus.poll_read()? {
///     mirror.dispatch(&mut bus, &mut message, |_, _| {})?;
/// }
/// let powered = mirror.properties("/org/bluez/hci0", "org.bluez.Adapter1")
///     .and_then(|adapter| adapter.flag("Powered"));
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct ObjectMirror {
    watch: NameWatch,
    service: String,
    root: Option<String>,
    generation: u64,
    snapshot: Option<u32>,
    /// Accepted signals received before the current snapshot.
    queued: Vec<ObjectSignal>,
    objects: Objects,
}

struct ObjectSignal {
    path: String,
    member: String,
    body: Vec<Value>,
}

impl ObjectSignal {
    fn take(message: &mut Message) -> Self {
        Self {
            path: message.path.take().expect("accepted signals have a path"),
            member: message
                .member
                .take()
                .expect("accepted signals have a member"),
            body: std::mem::take(&mut message.body),
        }
    }
}

impl ObjectMirror {
    /// Apply a message and return GetAll targets in signal order.
    pub fn dispatch_invalidated(
        &mut self,
        bus: &mut Connection,
        message: &mut Message,
    ) -> io::Result<(bool, Vec<(String, String)>)> {
        let mut invalidated = Vec::new();
        let handled = self.dispatch(bus, message, |change, _| {
            if let ObjectChange::Properties {
                path,
                interface,
                invalidated: true,
            } = change
            {
                invalidated.push((path.into(), interface.into()));
            }
        })?;
        Ok((handled, invalidated))
    }

    pub fn watch(bus: &mut Connection, service: &str, root: &str) -> io::Result<Self> {
        MirrorBuilder::new(service).root(root).start(bus)
    }

    pub fn owner(&self) -> Option<&str> {
        self.watch.owner(&self.service)
    }

    /// Changes whenever ownership changes. Pending caller requests belong to one generation.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn objects(&self) -> &Objects {
        &self.objects
    }

    pub fn properties(&self, path: &str, interface: &str) -> Option<&Properties> {
        self.objects.get(path, interface)
    }

    /// Install a standalone GetAll reply after checking its owner and request serial.
    pub fn replace_properties(&mut self, path: String, interface: String, values: Value) {
        if self.root.is_none() || self.properties(&path, &interface).is_some() {
            self.objects.replace(path, interface, values);
        }
    }

    /// Offer messages in receive order. Returns true for owner changes, snapshot replies and
    /// applied signals. May move the payload out of a handled message. Watch the generation
    /// to detect resets, including when a tree was empty. Snapshot errors remain in the message.
    pub fn dispatch(
        &mut self,
        bus: &mut Connection,
        message: &mut Message,
        mut changed: impl FnMut(ObjectChange<'_>, &Objects),
    ) -> io::Result<bool> {
        if let Some(change) = self.watch.handle(bus, message)? {
            self.generation += 1;
            self.snapshot = None;
            self.queued.clear();
            self.objects = Objects::default();

            if let (Some(owner), Some(root)) = (change.owner, &self.root) {
                self.snapshot = Some(bus.send(Message::call(
                    &owner,
                    root,
                    MANAGER,
                    "GetManagedObjects",
                    vec![],
                ))?);
            }

            return Ok(true);
        }

        let sender = message.sender.as_deref();
        let from_owner = self.owner().is_some_and(|owner| sender == Some(owner));

        match message.kind {
            Kind::Return | Kind::Error
                if self.snapshot.is_some()
                    && self.snapshot == message.reply_serial
                    && message.is_reply_from(self.owner()) =>
            {
                self.snapshot = None;

                if message.kind == Kind::Return
                    && let Some(value) = message.body.pop()
                {
                    for (path, interfaces) in entries(value) {
                        self.objects.added(path.clone(), interfaces);
                        changed(ObjectChange::Added(&path), &self.objects);
                    }
                }

                for signal in std::mem::take(&mut self.queued) {
                    self.apply_signal(signal, &mut changed);
                }

                Ok(true)
            }

            Kind::Signal if from_owner && self.accepts_signal(message) => {
                let signal = ObjectSignal::take(message);

                if self.snapshot.is_some() {
                    if self.queued.len() >= MAX_QUEUED_SIGNALS {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "too many queued object signals",
                        ));
                    }
                    self.queued.push(signal);
                    return Ok(false);
                }

                Ok(self.apply_signal(signal, &mut changed))
            }
            _ => Ok(false),
        }
    }

    fn accepts_signal(&self, message: &Message) -> bool {
        match (message.interface.as_deref(), message.member.as_deref()) {
            (Some(MANAGER), Some("InterfacesAdded" | "InterfacesRemoved")) => {
                self.root.is_some() && self.root.as_deref() == message.path.as_deref()
            }
            (Some(PROPS), Some("PropertiesChanged")) => message.path.is_some(),
            _ => false,
        }
    }

    fn apply_signal(
        &mut self,
        signal: ObjectSignal,
        changed: &mut impl FnMut(ObjectChange<'_>, &Objects),
    ) -> bool {
        let mut body = signal.body.into_iter();

        match signal.member.as_str() {
            "InterfacesAdded" => {
                let (Some(Value::Path(path)), Some(interfaces)) = (body.next(), body.next()) else {
                    return false;
                };

                self.objects.added(path.clone(), interfaces);
                changed(ObjectChange::Added(&path), &self.objects);
            }
            "InterfacesRemoved" => {
                let (Some(Value::Path(path)), Some(interfaces)) = (body.next(), body.next()) else {
                    return false;
                };

                self.objects.remove(&path, interfaces);
                changed(ObjectChange::Removed(&path), &self.objects);
            }
            "PropertiesChanged" => {
                let (Some(Value::String(interface)), Some(values), Some(Value::Array(_, invalid))) =
                    (body.next(), body.next(), body.next())
                else {
                    return false;
                };
                let path = signal.path.as_str();
                let Some(properties) = self.objects.existing(path, &interface) else {
                    return false;
                };

                properties.update(values);
                properties.invalidate(&invalid);
                changed(
                    ObjectChange::Properties {
                        path,
                        interface: &interface,
                        invalidated: !invalid.is_empty(),
                    },
                    &self.objects,
                );
            }
            _ => unreachable!("accepts_signal lets no other member through"),
        }

        true
    }
}
