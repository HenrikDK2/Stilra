#![forbid(unsafe_code)]
pub use stilra_time::{Date, LocalTime, TimeZone};
pub mod battery;
pub mod bluetooth;
pub mod brightness;
mod events;
pub mod network;
mod objects;

use brightness::Backlight;
use objects::{Objects, PROPS};
use std::{
    collections::HashMap,
    io,
    os::fd::{AsFd, AsRawFd, BorrowedFd, RawFd},
    path::Path,
};

use stilra_dbus::{Connection, Message, Value};

/// Service whose snapshot changed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Change {
    Network,
    Bluetooth,
    Battery,
    Brightness,
}

const SERVICE_COUNT: usize = 4;
const BROKER: &str = "org.freedesktop.DBus";
const DEFAULT_BACKLIGHT_ROOT: &str = "/sys/class/backlight";

/// Every service, in `Change` discriminant order.
const SERVICES: [Change; SERVICE_COUNT] = [
    Change::Network,
    Change::Bluetooth,
    Change::Battery,
    Change::Brightness,
];

impl Change {
    /// Well-known bus name of the service.
    fn name(self) -> &'static str {
        match self {
            Self::Network => network::NM,
            Self::Bluetooth => "org.bluez",
            Self::Battery => "org.freedesktop.UPower",
            Self::Brightness => "org.freedesktop.login1",
        }
    }
}

/// What a method call in flight was for, to interpret its reply.
enum Pending {
    /// `GetNameOwner` for a service.
    Owner,
    /// `GetManagedObjects`.
    Managed,
    /// `GetAll` for `(object path, interface)`.
    Properties(String, String),
    /// `GetSettings` for a network profile path.
    Profile(String),
    /// `GetSessionByPID`.
    Session,
    /// `SetBrightness`.
    SetBrightness,
    /// Fire-and-forget command; the reply carries nothing to store.
    Command,
    RegisterAgent,
    Pair,
    Discovery(bool, String),
}

#[derive(Default)]
struct Service {
    /// Unique bus name of the current owner; empty when the service is absent.
    owner: String,
    objects: Objects,
}

/// Register the requested interests and pass the ready raw fd to dispatch.
pub struct Interest<'a> {
    pub fd: BorrowedFd<'a>,
    pub readable: bool,
    pub writable: bool,
    pub priority: bool,
}

/// Owns the system bus and snapshots for its current service owners.
pub struct System {
    /// None when the system bus is unreachable or after a connection error.
    bus: Option<Connection>,
    services: [Service; SERVICE_COUNT],
    /// Calls in flight, keyed by message serial.
    pending: HashMap<u32, (Change, Pending)>,
    /// Logind session of this process; brightness needs it.
    session_path: Option<String>,
    backlight: Option<Backlight>,
    /// Sysfs directory scanned for backlight devices.
    backlights: std::path::PathBuf,
    /// Saved network profile settings, by profile path.
    profiles: Objects,
    bluetooth_agent: bluetooth::Agent,
    pub clock: TimeZone,
    last_error: Option<String>,
}

fn unavailable() -> io::Error {
    io::Error::new(io::ErrorKind::NotConnected, "service unavailable")
}

impl System {
    pub fn new() -> io::Result<Self> {
        // Flows point the panel at a private backlight directory.
        let root = std::env::var_os("WM_PANEL_BACKLIGHT_ROOT");
        let root = root
            .as_deref()
            .map_or(Path::new(DEFAULT_BACKLIGHT_ROOT), Path::new);

        Self::with_bus(Connection::system().ok(), root)
    }

    pub fn with_bus(bus: Option<Connection>, backlights: &Path) -> io::Result<Self> {
        let mut system = Self {
            bus,
            services: Default::default(),
            pending: HashMap::new(),
            backlight: Backlight::read(backlights),
            backlights: backlights.into(),
            session_path: None,
            profiles: Objects::default(),
            bluetooth_agent: Default::default(),
            clock: TimeZone::load().unwrap_or_else(|_| TimeZone::utc()),
            last_error: None,
        };

        for service in SERVICES {
            let Some(bus) = system.bus.as_mut() else {
                break;
            };

            let name = service.name();

            bus.add_match(&format!(
                "type='signal',sender='{BROKER}',interface='{BROKER}',\
                 member='NameOwnerChanged',arg0='{name}'"
            ))?;
            bus.add_match(&format!("type='signal',sender='{name}'"))?;

            let lookup = Message::bus("GetNameOwner", vec![Value::String(name.into())]);

            system.send(service, lookup, Pending::Owner)?;
        }

        Ok(system)
    }

    pub fn reload_timezone(&mut self) -> io::Result<()> {
        self.clock = TimeZone::load()?;
        Ok(())
    }

    pub fn fds(&self) -> impl Iterator<Item = Interest<'_>> {
        let bus = self.bus.iter().map(|bus| Interest {
            fd: bus.as_fd(),
            readable: true,
            writable: bus.wants_write(),
            priority: false,
        });
        let hardware = self
            .backlight
            .iter()
            .filter_map(Backlight::notification_fd)
            .map(|fd| Interest {
                fd,
                readable: false,
                writable: false,
                priority: true,
            });

        bus.chain(hardware)
    }

    pub fn dispatch(&mut self, ready_fd: RawFd) -> Vec<Change> {
        let mut changes = Vec::new();
        self.dispatch_into(ready_fd, &mut changes);

        changes
    }

    /// Reuse a caller-owned buffer across epoll batches.
    pub fn dispatch_into(&mut self, ready_fd: RawFd, changes: &mut Vec<Change>) {
        let backlight_ready = self
            .backlight
            .as_ref()
            .and_then(Backlight::notification_fd)
            .is_some_and(|fd| fd.as_raw_fd() == ready_fd);

        if backlight_ready {
            if let Err(error) = self.refresh_brightness() {
                self.backlight = None;
                self.last_error = Some(error.to_string());
            }

            if !changes.contains(&Change::Brightness) {
                changes.push(Change::Brightness);
            }

            return;
        }

        let Some(bus) = self.bus.as_mut() else { return };

        if ready_fd != bus.as_fd().as_raw_fd() {
            return;
        }

        let result = bus
            .flush()
            .and_then(|_| bus.poll_read())
            .and_then(|messages| {
                for message in messages {
                    if let Some(change) = self.event(message)?
                        && !changes.contains(&change)
                    {
                        changes.push(change);
                    }
                }

                Ok(())
            });

        if let Err(error) = result {
            self.disconnect(error, changes);
        }
    }

    /// Drop the bus and every snapshot after a connection error, and report
    /// all services as changed.
    fn disconnect(&mut self, error: io::Error, changes: &mut Vec<Change>) {
        self.last_error = Some(error.to_string());
        self.bus = None;
        self.services = Default::default();
        self.pending.clear();
        self.profiles = Objects::default();
        self.bluetooth_agent = Default::default();
        self.session_path = None;

        for service in SERVICES {
            if !changes.contains(&service) {
                changes.push(service);
            }
        }
    }

    pub fn take_error(&mut self) -> Option<String> {
        self.last_error.take()
    }

    fn objects(&self, service: Change) -> &Objects {
        &self.services[service as usize].objects
    }

    fn owner(&self, service: Change) -> io::Result<&str> {
        let owner = &self.services[service as usize].owner;

        if owner.is_empty() {
            Err(unavailable())
        } else {
            Ok(owner)
        }
    }

    fn send(&mut self, service: Change, msg: Message, pending: Pending) -> io::Result<()> {
        let serial = self.bus.as_mut().ok_or_else(unavailable)?.send(msg)?;
        self.pending.insert(serial, (service, pending));

        Ok(())
    }

    fn set_bool(
        &mut self,
        service: Change,
        path: &str,
        interface: &str,
        key: &str,
        value: bool,
    ) -> io::Result<()> {
        let msg = Message::call(
            self.owner(service)?,
            path,
            PROPS,
            "Set",
            vec![
                Value::String(interface.into()),
                Value::String(key.into()),
                Value::Variant(Box::new(Value::Bool(value))),
            ],
        );
        self.send(service, msg, Pending::Command)
    }
}
