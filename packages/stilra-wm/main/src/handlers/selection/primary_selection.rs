//! `zwp_primary_selection_device_manager_v1`: select-to-copy, middle-click-to-paste.
//!
//! The primary selection is separate from the clipboard (`data_device.rs`): own owner, own
//! offers, own cancel. Only the focused client may set it. It survives focus changes and is
//! re-offered to the newly focused client. Data-control clients (ext and wlr) see every change
//! and may set it without focus; their side lives in `data_control.rs`. The X11 PRIMARY selection
//! is not bridged.
use super::data_control::{ControlSource, Owner};
use crate::handlers::user_data::Data;
use crate::handlers::*;
use std::sync::{Arc, Mutex};
use wayland_protocols::wp::primary_selection::zv1::server::{
    zwp_primary_selection_device_manager_v1 as manager, zwp_primary_selection_device_v1 as device,
    zwp_primary_selection_offer_v1 as offer, zwp_primary_selection_source_v1 as source,
};

pub type PrimaryDevice = device::ZwpPrimarySelectionDeviceV1;
pub type PrimarySource = source::ZwpPrimarySelectionSourceV1;
type PrimaryOffer = offer::ZwpPrimarySelectionOfferV1;

/// Primary selection state; lives inside `Clipboard`.
#[derive(Default)]
pub struct Primary {
    devices: Vec<PrimaryDevice>,
    source: Option<PrimarySource>,
    /// Owned by a data-control client; at most one of this and `source`.
    pub(super) control: Option<Arc<dyn ControlSource>>,
    /// Bumped on every offer round; older offers can no longer be received.
    generation: u64,
    /// Bumped on every data-control announcement; stale data-control offers cannot receive.
    pub(super) control_generation: u64,
}

impl Primary {
    pub(super) fn is_unused(&self) -> bool {
        self.devices.is_empty() && self.source.is_none() && self.control.is_none()
    }
}

/// What a primary offer remembers: its owner and the round it was made in.
struct Snapshot {
    owner: Option<Owner>,
    generation: u64,
}

unbound!(Snapshot);

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::ZwpPrimarySelectionDeviceManagerV1, _>(1, Data(()));
}

impl State {
    fn is_focused_client(&self, id: &wayland_server::backend::ObjectId) -> bool {
        self.focused
            .as_ref()
            .is_some_and(|focused| focused.id().same_client_as(id))
    }
}

global!(manager::ZwpPrimarySelectionDeviceManagerV1);

requests!(
    manager::ZwpPrimarySelectionDeviceManagerV1,
    Data<()>,
    |s, _obj, req, _ud, init| {
        match req {
            manager::Request::CreateSource { id } => {
                init.init(id, Data(Mutex::new(Vec::<String>::new())));
            }
            manager::Request::GetDevice { id, .. } => {
                let device = init.init(id, Data(()));

                if super::mimes::too_many_devices(&s.selection.clipboard.primary.devices, &device) {
                    device.post_error(0u32, "too many primary selection devices");
                    return;
                }

                if s.is_focused_client(&device.id()) {
                    if s.session.lock.locked() {
                        device.selection(None);
                    } else {
                        s.selection.clipboard.primary.offer(&device);
                    }
                }

                s.selection.clipboard.primary.devices.push(device);
            }
            _ => {}
        }
    }
);

tracked_requests!(
    source::ZwpPrimarySelectionSourceV1,
    Data<Mutex<Vec<String>>>,
    |_s, _obj, req, mimes, _init| {
        if let source::Request::Offer { mime_type } = req {
            super::mimes::add(
                &mut mimes
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
                mime_type,
            );
        }
    }
);

tracked_requests!(
    device::ZwpPrimarySelectionDeviceV1,
    Data<()>,
    |s, dev, req, _ud, _init| {
        if let device::Request::SetSelection { source, .. } = req
            && !s.session.lock.locked()
            && s.is_focused_client(&dev.id())
        {
            s.replace_primary(source, None);
        }
    }
);

requests!(
    offer::ZwpPrimarySelectionOfferV1,
    Snapshot,
    |s, obj, req, snapshot, _init| {
        if let offer::Request::Receive { mime_type, fd } = req
            && !s.session.lock.locked()
            && s.selection.clipboard.primary.generation == snapshot.generation
            && s.is_focused_client(&obj.id())
            && let Some(owner) = &snapshot.owner
        {
            owner.send(&mime_type, fd, &mut s.selection.clipboard.writes);
        }
    }
);

impl Primary {
    /// Who owns the primary selection now, if anyone.
    pub(super) fn owner(&self) -> Option<Owner> {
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

    fn offer(&self, dev: &PrimaryDevice) {
        let Some(owner) = self.owner() else {
            dev.selection(None);
            return;
        };

        let (Some(client), Some(handle)) = (dev.client(), dev.handle().upgrade()) else {
            return;
        };

        let snapshot = Snapshot {
            owner: Some(owner.clone()),
            generation: self.generation,
        };

        if let Ok(offer) = client.create_resource::<PrimaryOffer, _, State>(
            &handle.into(),
            dev.version(),
            snapshot,
        ) {
            dev.data_offer(&offer);

            for mime in owner.mimes() {
                offer.offer(mime);
            }

            dev.selection(Some(&offer));
        }
    }
}

impl State {
    /// A new owner takes the primary selection; the old one is cancelled. `None`, `None` clears.
    pub(super) fn replace_primary(
        &mut self,
        source: Option<PrimarySource>,
        control: Option<Arc<dyn ControlSource>>,
    ) {
        let primary = &mut self.selection.clipboard.primary;

        let same_source = source.is_some() && source == primary.source;
        let same_control = control.is_some()
            && control.as_ref().map(|c| c.id()) == primary.control.as_ref().map(|c| c.id());

        if same_source
            || same_control
            || (source.is_none() && control.is_none() && primary.owner().is_none())
        {
            return;
        }

        if let Some(old) = primary.source.take()
            && old.is_alive()
        {
            old.cancelled();
        }

        if let Some(old) = primary.control.take() {
            old.cancel();
        }

        primary.source = source;
        primary.control = control;

        self.primary_focus();
        self.announce_primary_controls();
    }

    /// A data-control client set (or, with `None`, cleared) the primary selection.
    pub(crate) fn control_select_primary(&mut self, source: Option<Arc<dyn ControlSource>>) {
        self.replace_primary(None, source);
    }

    /// Tells every data-control device the primary selection changed.
    fn announce_primary_controls(&mut self) {
        self.selection
            .clipboard
            .controls
            .retain(|device| device.is_alive());
        self.selection.clipboard.primary.control_generation = self
            .selection
            .clipboard
            .primary
            .control_generation
            .wrapping_add(1);

        let generation = self.selection.clipboard.primary.control_generation;
        let owner = self.selection.clipboard.primary.owner();

        for device in &self.selection.clipboard.controls {
            device.announce_primary(owner.as_ref(), generation);
        }
    }

    /// Offers the current primary selection to the focused client's devices.
    pub fn primary_focus(&mut self) {
        let generation = self.selection.clipboard.primary.generation;
        self.selection.clipboard.primary.generation = generation.wrapping_add(1);
        let locked = self.session.lock.locked();

        for device in &self.selection.clipboard.primary.devices {
            if !device.is_alive() {
                continue;
            }

            if locked {
                device.selection(None);
            } else if self.is_focused_client(&device.id()) {
                self.selection.clipboard.primary.offer(device);
            }
        }
    }

    /// Drops dead devices; clears the selection when its owner died.
    pub fn primary_cleanup(&mut self, policy_changed: bool) {
        let primary = &mut self.selection.clipboard.primary;
        primary.devices.retain(Resource::is_alive);

        let source_died = primary.source.as_ref().is_some_and(|s| !s.is_alive());
        let control_died = primary
            .control
            .as_ref()
            .is_some_and(|c| !c.is_alive() || (policy_changed && !c.authorized()));

        if source_died || control_died {
            primary.source = None;
            primary.control = None;
            self.primary_focus();
            self.announce_primary_controls();
        }
    }
}
