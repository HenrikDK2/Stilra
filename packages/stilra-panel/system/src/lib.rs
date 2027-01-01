//! Panel system controls and state: network, Bluetooth and power through the service libraries.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
pub use stilra_time::{Date, LocalTime, MonthSelection, TimeZone};
mod alerts;
pub use alerts::NetworkAlert;
pub mod battery;
pub mod bluetooth;
pub mod brightness;
mod events;
pub mod network;
mod vpn;
pub use panel_zerotier_service as zerotier;

use std::{
    env, io,
    os::fd::{AsFd, AsRawFd, BorrowedFd, RawFd},
    path::Path,
};

use stilra_backlight::{Backlight, SYSFS};

use stilra_dbus::{BusEndpoint, Connection, Service, ServiceBus, unavailable};
use stilra_login::SessionControl;

/// Neither `TZ` nor `/etc/localtime` names a zone: the system zone is UTC, which is not a fault.
fn unconfigured_zone(error: &io::Error, tz_is_set: bool) -> bool {
    !tz_is_set && error.kind() == io::ErrorKind::NotFound
}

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
    endpoint: Option<BusEndpoint>,
    bus_key: u32,
    session: Option<SessionControl>,
    backlight: Option<Backlight>,
    backlight_key: u32,
    /// Sysfs directory scanned for backlight devices.
    backlights: std::path::PathBuf,
    network: Option<stilra_network_client::Network>,
    vpn: vpn::VpnMemory,
    alerts: alerts::Alerts,
    bluetooth: Option<stilra_bluetooth::Bluetooth>,
    battery: Option<stilra_upower::BatteryMonitor>,
    pub clock: TimeZone,
    last_error: Option<String>,
}

impl System {
    pub fn new() -> io::Result<Self> {
        let _stall = stilra_log::StallGuard::start("panel-system", "connect", 250);
        // Flows point the panel at a private backlight directory.
        let root = stilra_sys::test_var!("WM_PANEL_BACKLIGHT_ROOT");
        let root = root.as_deref().map_or(Path::new(SYSFS), Path::new);

        let mut endpoint = BusEndpoint::new(ServiceBus::System)?;
        let bus = match endpoint.connect().or_else(|_| endpoint.recover()) {
            Ok(bus) => Some(bus),
            Err(error) => {
                stilra_log::warn!("panel-system", "system bus unavailable at startup: {error}");
                None
            }
        };
        let mut system = Self::with_bus(bus, root)?;
        system.endpoint = Some(endpoint);

        Ok(system)
    }

    pub fn with_bus(bus: Option<Connection>, backlights: &Path) -> io::Result<Self> {
        let clock = match TimeZone::load() {
            Ok(tz) => tz,
            Err(error) => {
                if !unconfigured_zone(&error, env::var_os("TZ").is_some()) {
                    stilra_log::warn!(
                        "panel-system",
                        "timezone load failed, falling back to UTC: {error}"
                    );
                }

                TimeZone::utc()
            }
        };
        let mut system = Self {
            bus: None,
            endpoint: None,
            bus_key: 1 << 28,
            backlight: brightness::discover(backlights),
            backlight_key: 1,
            backlights: backlights.into(),
            session: None,
            network: None,
            vpn: vpn::VpnMemory::load(),
            alerts: alerts::Alerts::default(),
            bluetooth: None,
            battery: None,
            clock,
            last_error: None,
        };

        if let Some(bus) = bus {
            system.attach_bus(bus)?;
        }

        Ok(system)
    }

    fn attach_bus(&mut self, mut bus: Connection) -> io::Result<()> {
        let _stall = stilra_log::StallGuard::start("panel-system", "attach_bus", 250);
        let network = Service::connect(&mut bus)?;
        let bluetooth = stilra_bluetooth::Bluetooth::builder()
            .agent_path("/org/stilra/Panel/Agent")
            .attach(&mut bus)?;
        let battery = Service::connect(&mut bus)?;
        let session = Service::connect(&mut bus)?;
        self.network = Some(network);
        self.vpn.rearm();
        self.bluetooth = Some(bluetooth);
        self.battery = Some(battery);
        self.session = Some(session);
        self.bus = Some(bus);
        self.bus_key = (1 << 28) | ((self.bus_key + 1) & ((1 << 28) - 1));

        Ok(())
    }

    pub fn fds(&self) -> impl Iterator<Item = Interest<'_>> {
        let bus = self.bus.iter().map(|bus| Interest {
            fd: bus.as_fd(),
            key: self.bus_key,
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

        let recovery = self
            .endpoint
            .iter()
            .flat_map(BusEndpoint::watches)
            .enumerate()
            .map(|(index, fd)| Interest {
                fd,
                key: (1 << 29) | index as u32,
                readable: true,
                writable: false,
                priority: false,
            });

        bus.chain(hardware).chain(recovery)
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
                stilra_log::warn!("panel-system", "backlight refresh failed: {error}");
                self.backlight = None;
                self.last_error = Some(error.to_string());
            }

            // perf-ok: bounded by the few `Change` kinds.
            if !changes.contains(&Change::Brightness) {
                changes.push(Change::Brightness);
            }

            return;
        }

        let Some(bus) = self.bus.as_mut() else {
            if let Some(endpoint) = &mut self.endpoint
                && endpoint.watches().any(|fd| fd.as_raw_fd() == ready_fd)
                && let Some(bus) = endpoint.ready()
                && let Err(error) = self.attach_bus(bus)
            {
                stilra_log::warn!("panel-system", "system bus reattach failed: {error}");
                self.last_error = Some(error.to_string());
            }

            return;
        };

        if ready_fd != bus.as_fd().as_raw_fd() {
            return;
        }

        let _stall = stilra_log::StallGuard::start("panel-system", "dbus_dispatch", 100);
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

            if let Some(endpoint) = &mut self.endpoint
                && let Ok(bus) = endpoint.recover()
                && let Err(error) = self.attach_bus(bus)
            {
                stilra_log::warn!("panel-system", "system bus recovery attach failed: {error}");
                self.last_error = Some(error.to_string());
            }
        }
    }

    /// Drop the bus and every snapshot after a connection error, and report
    /// all services as changed.
    fn disconnect(&mut self, error: io::Error, changes: &mut Vec<Change>) {
        stilra_log::warn!("panel-system", "system bus disconnected: {error}");
        self.last_error = Some(error.to_string());
        self.bus = None;
        self.network = None;
        self.alerts = alerts::Alerts::default();
        self.bluetooth = None;
        self.battery = None;
        self.session = None;

        for service in SERVICES {
            // perf-ok: bounded by the few `Change` kinds.
            if !changes.contains(&service) {
                changes.push(service);
            }
        }
    }

    pub fn take_error(&mut self) -> Option<String> {
        self.last_error.take()
    }
}

#[cfg(test)]
mod zone_tests {
    use super::unconfigured_zone;
    use std::io::{Error, ErrorKind};

    #[test]
    fn only_an_unconfigured_system_zone_is_quiet() {
        let absent = Error::from(ErrorKind::NotFound);
        assert!(unconfigured_zone(&absent, false));
        assert!(!unconfigured_zone(&absent, true), "TZ names a missing zone");

        let unreadable = Error::from(ErrorKind::PermissionDenied);
        assert!(!unconfigured_zone(&unreadable, false));
        assert!(!unconfigured_zone(
            &Error::from(ErrorKind::InvalidData),
            false
        ));
    }
}
