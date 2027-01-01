//! Background service handles, mount refresh state, and GVfs mount tracker.

use std::io;

use files_ops::{
    lanes::{Lanes, Priority},
    loader::Task,
};
use stilra_dbus::{Connection, Kind, Message, Service, ServiceBus};
use stilra_os_files::mountinfo::Mount;

use crate::mounts::Mounts;

pub const PLACES_TOKEN: u64 = 0;
pub const DEVICES_TOKEN: u64 = 1;
pub const TIME_ZONE_TOKEN: u64 = u64::MAX;
pub const QUIET_NS: u64 = 1_000_000_000;

const TRACKER: &str = "org.gtk.vfs.MountTracker";

pub struct MountTracker;

impl Service for MountTracker {
    type Event = bool;
    const BUS: ServiceBus = ServiceBus::Session;

    fn attach_bus(bus: &mut Connection) -> io::Result<Self> {
        bus.add_match(&format!(
            "type='signal',sender='org.gtk.vfs.Daemon',interface='{TRACKER}'"
        ))?;
        Ok(Self)
    }

    fn on_message(&mut self, _: &mut Connection, message: &mut Message) -> io::Result<bool> {
        Ok(message.kind == Kind::Signal
            && message.interface.as_deref() == Some(TRACKER)
            && matches!(message.member.as_deref(), Some("Mounted" | "Unmounted")))
    }
}

#[derive(Default)]
pub enum MountRefresh {
    #[default]
    Idle,
    Pending(Vec<Mount>),
    RetryDevices,
}

pub struct Services<D: 'static> {
    pub places_pending: bool,
    pub text_pending: bool,
    /// Confirmed Runs not yet started; closing waits for them.
    pub runs_pending: usize,
    pub runs_close_due_ns: Option<u64>,
    pub mount_refresh: MountRefresh,
    pub gvfs: Option<stilra_app::system_bus::SystemHandle<'static, D, MountTracker>>,
    pub udisks: Option<stilra_app::system_bus::SystemHandle<'static, D, stilra_udisks::Client>>,
    pub gvfs_due: Option<u64>,
    pub space_due: Option<u64>,
    pub trim_due: Option<u64>,
    pub tile_symbols_requested: bool,
    pub first_icons: stilra_app::ui::icon::Hold,
}

impl<D: 'static> Default for Services<D> {
    fn default() -> Self {
        Self {
            places_pending: false,
            text_pending: false,
            runs_pending: 0,
            runs_close_due_ns: None,
            mount_refresh: MountRefresh::default(),
            gvfs: None,
            udisks: None,
            gvfs_due: None,
            space_due: None,
            trim_due: None,
            tile_symbols_requested: false,
            first_icons: stilra_app::ui::icon::Hold::default(),
        }
    }
}

impl<D: 'static> Services<D> {
    pub fn submit_devices(&mut self, lanes: &mut Lanes, mounts: Vec<Mount>, hidden: &[String]) {
        self.mount_refresh = if lanes.load(
            DEVICES_TOKEN,
            None,
            Priority::Visible,
            Task::Devices(mounts, hidden.to_vec()),
        ) {
            MountRefresh::Idle
        } else {
            MountRefresh::RetryDevices
        };
    }

    /// A loader completion can free capacity. Retry only the rejected device
    /// scan, leaving newer mount events to run their full refresh below.
    pub fn retry_devices(&mut self, lanes: &mut Lanes, mounts: &Mounts, hidden: &[String]) {
        if matches!(self.mount_refresh, MountRefresh::RetryDevices) {
            self.submit_devices(lanes, mounts.snapshot(), hidden);
        }
    }
}
