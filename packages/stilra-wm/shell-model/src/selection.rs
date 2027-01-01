//! The clipboards and the drag in progress between clients. No protocol object is
//! created here; the handlers do that.

use std::{os::fd::OwnedFd, sync::Arc};
use wayland_protocols::wp::primary_selection::zv1::server::{
    zwp_primary_selection_device_v1 as device, zwp_primary_selection_source_v1 as primary_source,
};
use wayland_protocols::xdg::shell::server::xdg_toplevel;
use wayland_server::{
    Resource,
    backend::ObjectId,
    protocol::{
        wl_data_device::WlDataDevice, wl_data_device_manager::DndAction,
        wl_data_offer::WlDataOffer, wl_data_source, wl_data_source::WlDataSource, wl_surface,
        wl_surface::WlSurface,
    },
};

pub type PrimaryDevice = device::ZwpPrimarySelectionDeviceV1;
pub type PrimarySource = primary_source::ZwpPrimarySelectionSourceV1;

/// A data-control source of either protocol.
pub trait ControlSource: Send + Sync {
    fn id(&self) -> ObjectId;
    fn is_alive(&self) -> bool;
    fn authorized(&self) -> bool;
    fn mimes(&self) -> Vec<String>;

    /// Whether the source offers `mime`, without copying the list.
    fn offers(&self, mime: &str) -> bool {
        self.mimes().iter().any(|offered| offered == mime)
    }

    fn send(&self, mime: &str, fd: OwnedFd);
    fn cancel(&self);
}

/// Most pending X11 text write FDs queued at once; excess requests drop their FD.
pub const MAX_PENDING_WRITES: usize = 64;

/// A data-control device of either protocol.
pub trait ControlDevice: Send + Sync {
    fn is_alive(&self) -> bool;
    fn same_client(&self, id: &ObjectId) -> bool;

    /// Offers the current selection, or announces that there is none.
    fn announce(&self, owner: Option<&Owner>, generation: u64);

    /// Offers the current primary selection, or announces that there is none. Ignored for
    /// devices of a protocol version without primary selection.
    fn announce_primary(&self, owner: Option<&Owner>, generation: u64);
}

/// Who holds the selection; offers keep the owner they were made for.
#[derive(Clone)]
pub enum Owner {
    Wl(wl_data_source::WlDataSource),
    Control(Arc<dyn ControlSource>),
    /// A `zwp_primary_selection_source_v1`.
    Primary(PrimarySource),
    /// Text copied in an X11 client.
    XText(Arc<[u8]>),
}

/// The clipboards and the drag in progress between clients.
#[derive(Default)]
pub struct Selection {
    pub clipboard: Clipboard,
    pub drag_drop: Option<DragDrop>,
}

#[derive(Default)]
pub struct Clipboard {
    pub devices: Vec<WlDataDevice>,
    pub source: Option<WlDataSource>,
    /// Selection owned by a data-control client; at most one of this, `source` and `x_text`.
    pub control: Option<Arc<dyn ControlSource>>,
    /// Data-control devices, told about every selection change.
    pub controls: Vec<Box<dyn ControlDevice>>,
    /// Primary selection, independent of the clipboard.
    pub primary: Primary,
    pub generation: u64,
    pub control_generation: u64,
    pub native_changed: bool,
    pub x_text: Option<std::sync::Arc<[u8]>>,
    pub writes: Vec<(std::fs::File, std::sync::Arc<[u8]>)>,
}

impl Clipboard {
    pub fn is_unused(&self) -> bool {
        self.devices.is_empty()
            && self.source.is_none()
            && self.control.is_none()
            && self.controls.is_empty()
            && self.primary.is_unused()
    }
}

impl Clipboard {
    pub fn drag_device(&self, surface: &wl_surface::WlSurface) -> Option<&WlDataDevice> {
        self.devices
            .iter()
            .rev()
            .find(|device| device.is_alive() && device.id().same_client_as(&surface.id()))
    }

    pub fn take_wl_source(&mut self) -> Option<WlDataSource> {
        self.source.take()
    }

    /// Who owns the selection now, if anyone.
    pub fn owner(&self) -> Option<Owner> {
        if let Some(control) = self
            .control
            .as_ref()
            .filter(|c| c.is_alive() && c.authorized())
        {
            return Some(Owner::Control(control.clone()));
        }

        if let Some(source) = self.source.as_ref().filter(|s| s.is_alive()) {
            return Some(Owner::Wl(source.clone()));
        }

        self.x_text.clone().map(Owner::XText)
    }
}

/// Primary selection state; lives inside `Clipboard`.
#[derive(Default)]
pub struct Primary {
    pub devices: Vec<PrimaryDevice>,
    pub source: Option<PrimarySource>,
    /// Owned by a data-control client; at most one of this and `source`.
    pub control: Option<Arc<dyn ControlSource>>,
    /// Bumped on every offer round; older offers can no longer be received.
    pub generation: u64,
    /// Bumped on every data-control announcement; stale data-control offers cannot receive.
    pub control_generation: u64,
}

impl Primary {
    pub fn is_unused(&self) -> bool {
        self.devices.is_empty() && self.source.is_none() && self.control.is_none()
    }
}

impl Primary {
    /// Who owns the primary selection now, if anyone.
    pub fn owner(&self) -> Option<Owner> {
        if let Some(control) = self
            .control
            .as_ref()
            .filter(|c| c.is_alive() && c.authorized())
        {
            return Some(Owner::Control(control.clone()));
        }

        self.source
            .as_ref()
            .filter(|source| source.is_alive())
            .map(|source| Owner::Primary(source.clone()))
    }
}

#[derive(Default)]
pub struct Source {
    pub mimes: Vec<String>,
    pub actions: Option<DndAction>,
    pub used: bool,
    pub extension: Extension,
}

pub struct Target {
    pub device: WlDataDevice,
    pub surface: WlSurface,
    pub offer: Option<WlDataOffer>,
}

pub struct DragDrop {
    pub source: Option<WlDataSource>,
    pub origin: WlSurface,
    pub grab: Grab,
    pub icon: Option<WlSurface>,
    pub moving: Option<u32>,
    pub target: Option<Target>,
}

#[derive(Clone, Copy)]
pub enum Grab {
    Pointer(u32),
    Keyboard(u32),
    Touch {
        device: usize,
        slot: u32,
        point: (f64, f64),
    },
}

impl Grab {
    pub fn point(self, pointer: (f64, f64)) -> (f64, f64) {
        match self {
            Self::Touch { point, .. } => point,
            _ => pointer,
        }
    }

    pub fn code(self) -> u32 {
        match self {
            Self::Pointer(button) => button,
            Self::Keyboard(key) => key,
            Self::Touch { slot, .. } => slot,
        }
    }

    pub fn is_contact(self, device: usize, slot: Option<u32>) -> bool {
        matches!(self, Self::Touch { device: owner, slot: contact, .. }
            if owner == device && slot.is_none_or(|slot| slot == contact))
    }
}

#[derive(Clone)]
pub struct Attachment {
    pub top: xdg_toplevel::XdgToplevel,
    pub offset: (i32, i32),
    pub generation: u64,
}

#[derive(Default)]
pub struct Extension {
    pub requested: bool,
    pub ended: bool,
    pub attached: Option<Attachment>,
}
