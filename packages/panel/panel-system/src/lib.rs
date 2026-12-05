#![forbid(unsafe_code)]
pub use stilra_time::{Date, LocalTime, MonthSelection, TimeZone};
pub mod battery;
pub mod bluetooth;
pub mod brightness;
mod events;
pub mod network;

use std::{
    io,
    os::fd::{AsFd, AsRawFd, BorrowedFd, RawFd},
    path::Path,
};

use stilra_backlight::{Backlight, SYSFS};

use stilra_dbus::Connection;
use stilra_login::SessionControl;

/// Service whose snapshot changed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Change {
    Network,
    Bluetooth,
    Battery,
    Brightness,
}

const SERVICE_COUNT: usize = 4;

/// Every service, in `Change` discriminant order.
const SERVICES: [Change; SERVICE_COUNT] = [
    Change::Network,
    Change::Bluetooth,
    Change::Battery,
    Change::Brightness,
];

/// Register the requested interests and pass the ready raw fd to dispatch.
pub struct Interest<'a> {
    pub fd: BorrowedFd<'a>,
    /// Identity of the open file description, even after descriptor reuse.
    pub key: u32,
    pub readable: bool,
    pub writable: bool,
    pub priority: bool,
}

/// Owns the system bus and snapshots for its current service owners.
pub struct System {
    /// None when the system bus is unreachable or after a connection error.
    bus: Option<Connection>,
    session: Option<SessionControl>,
    backlight: Option<Backlight>,
    backlight_key: u32,
    /// Sysfs directory scanned for backlight devices.
    backlights: std::path::PathBuf,
    network: Option<stilra_network::Network>,
    bluetooth: Option<stilra_bluetooth::Bluetooth>,
    battery: Option<stilra_upower::BatteryMonitor>,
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
        let root = root.as_deref().map_or(Path::new(SYSFS), Path::new);

        Self::with_bus(Connection::system().ok(), root)
    }

    pub fn with_bus(bus: Option<Connection>, backlights: &Path) -> io::Result<Self> {
        let mut system = Self {
            bus,
            backlight: brightness::discover(backlights),
            backlight_key: 1,
            backlights: backlights.into(),
            session: None,
            network: None,
            bluetooth: None,
            battery: None,
            clock: TimeZone::load().unwrap_or_else(|_| TimeZone::utc()),
            last_error: None,
        };

        if let Some(bus) = system.bus.as_mut() {
            system.network = Some(stilra_network::Network::attach(bus)?);
            system.bluetooth = Some(
                stilra_bluetooth::Bluetooth::builder()
                    .agent_path("/org/stilra/Panel/Agent")
                    .attach(bus)?,
            );
            system.battery = Some(stilra_upower::BatteryMonitor::attach(bus)?);
            system.session = Some(SessionControl::attach(bus)?);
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
            key: 0,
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
                key: self.backlight_key,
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
        self.network = None;
        self.bluetooth = None;
        self.battery = None;
        self.session = None;

        for service in SERVICES {
            if !changes.contains(&service) {
                changes.push(service);
            }
        }
    }

    pub fn take_error(&mut self) -> Option<String> {
        self.last_error.take()
    }
}
