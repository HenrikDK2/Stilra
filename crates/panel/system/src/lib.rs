#![forbid(unsafe_code)]
mod calendar;
pub mod clock;
mod tz_rule;
pub use calendar::Date;
pub mod battery;
pub mod bluetooth;
pub mod brightness;
mod events;
pub mod network;
mod objects;

use brightness::Backlight;
use objects::{Objects, PROPS};
use shared_dbus::{Connection, Message, Value};
use std::{
    collections::HashMap,
    io,
    os::fd::{AsFd, AsRawFd, BorrowedFd, RawFd},
    path::Path,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Change {
    Network,
    Bluetooth,
    Battery,
    Brightness,
}

const SERVICES: [Change; 4] = [
    Change::Network,
    Change::Bluetooth,
    Change::Battery,
    Change::Brightness,
];
impl Change {
    fn name(self) -> &'static str {
        match self {
            Self::Network => network::NM,
            Self::Bluetooth => "org.bluez",
            Self::Battery => "org.freedesktop.UPower",
            Self::Brightness => "org.freedesktop.login1",
        }
    }
}

enum Pending {
    Owner,
    Managed,
    Properties(String, String),
    Profile(String),
    Session,
    SetBrightness,
    Command,
}

#[derive(Default)]
struct Service {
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
    bus: Option<Connection>,
    services: [Service; 4],
    pending: HashMap<u32, (Change, Pending)>,
    session_path: Option<String>,
    backlight: Option<Backlight>,
    brightness_event: Option<std::fs::File>,
    profiles: Objects,
    pub clock: clock::Clock,
    last_error: Option<String>,
}

fn unavailable() -> io::Error {
    io::Error::new(io::ErrorKind::NotConnected, "service unavailable")
}

impl System {
    pub fn new() -> io::Result<Self> {
        Self::with_bus(Connection::system().ok(), Path::new("/sys/class/backlight"))
    }

    pub fn with_bus(bus: Option<Connection>, backlights: &Path) -> io::Result<Self> {
        let backlight = Backlight::read(backlights);
        let brightness_event = backlight.as_ref().and_then(Backlight::notification_file);
        let mut system = Self {
            bus,
            services: Default::default(),
            pending: HashMap::new(),
            backlight,
            brightness_event,
            session_path: None,
            profiles: Objects::default(),
            clock: clock::Clock::load().unwrap_or_else(|_| clock::Clock::utc()),
            last_error: None,
        };
        for service in SERVICES {
            let Some(bus) = system.bus.as_mut() else {
                break;
            };
            let name = service.name();
            let broker = "org.freedesktop.DBus";
            bus.add_match(&format!(
                "type='signal',sender='{broker}',interface='{broker}',\
                 member='NameOwnerChanged',arg0='{name}'"
            ))?;
            bus.add_match(&format!("type='signal',sender='{}'", service.name()))?;
            system.send(
                service,
                Message::bus("GetNameOwner", vec![Value::String(service.name().into())]),
                Pending::Owner,
            )?;
        }
        Ok(system)
    }

    pub fn reload_timezone(&mut self) -> io::Result<()> {
        self.clock = clock::Clock::load()?;
        Ok(())
    }

    pub fn fds(&self) -> impl Iterator<Item = Interest<'_>> {
        let bus = self.bus.iter().map(|bus| Interest {
            fd: bus.as_fd(),
            readable: true,
            writable: bus.wants_write(),
            priority: false,
        });
        let hardware = self.brightness_event.iter().map(|file| Interest {
            fd: file.as_fd(),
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
        if let Some(file) = &self.brightness_event
            && file.as_raw_fd() == ready_fd
        {
            use std::os::unix::fs::FileExt;
            let mut bytes = [0; 32];
            if let Err(error) = file
                .read_at(&mut bytes, 0)
                .and_then(|_| self.refresh_brightness())
            {
                self.brightness_event = None;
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
            self.last_error = Some(error.to_string());
            self.bus = None;
            self.services = Default::default();
            self.pending.clear();
            self.profiles = Objects::default();
            self.session_path = None;
            for service in SERVICES {
                if !changes.contains(&service) {
                    changes.push(service);
                }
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
