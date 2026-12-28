use super::data_control::{ControlDevice, ControlSource, Owner};
use super::dnd::{Source, source};
use crate::handlers::*;
use std::sync::{Arc, Mutex};
use wl_data_device::WlDataDevice;
use wl_data_source::WlDataSource;
#[derive(Default)]
pub struct Clipboard {
    devices: Vec<WlDataDevice>,
    source: Option<WlDataSource>,
    /// Selection owned by a data-control client; at most one of this, `source` and `x_text`.
    pub(super) control: Option<Arc<dyn ControlSource>>,
    /// Data-control devices, told about every selection change.
    pub(super) controls: Vec<Box<dyn ControlDevice>>,
    /// Primary selection, independent of the clipboard.
    pub(super) primary: super::primary_selection::Primary,
    generation: u64,
    pub(super) control_generation: u64,
    pub native_changed: bool,
    pub x_text: Option<std::sync::Arc<[u8]>>,
    pub writes: Vec<(std::fs::File, std::sync::Arc<[u8]>)>,
}

impl Clipboard {
    fn is_unused(&self) -> bool {
        self.devices.is_empty()
            && self.source.is_none()
            && self.control.is_none()
            && self.controls.is_empty()
            && self.primary.is_unused()
    }
}

struct Offer {
    owner: Option<Owner>,
    generation: u64,
}
global!(wl_data_device_manager::WlDataDeviceManager);
requests!(
    wl_data_device_manager::WlDataDeviceManager,
    (),
    |s, _obj, req, _ud, init| {
        match req {
            wl_data_device_manager::Request::GetDataDevice { id, .. } => {
                let dev = init.init(id, ());

                if super::mimes::too_many_devices(&s.selection.clipboard.devices, &dev) {
                    dev.post_error(wl_data_device::Error::Role, "too many data devices");
                    return;
                }

                if s.focused
                    .as_ref()
                    .is_some_and(|f| f.id().same_client_as(&dev.id()))
                {
                    if s.session.lock.locked() {
                        dev.selection(None);
                    } else {
                        s.selection.clipboard.offer(&dev);
                    }
                }

                s.selection.clipboard.devices.push(dev);
            }
            wl_data_device_manager::Request::CreateDataSource { id } => {
                init.init(id, Mutex::new(Source::default()));
            }
            _ => {}
        }
    }
);
tracked_requests!(
    wl_data_source::WlDataSource,
    Mutex<Source>,
    |_s, object, req, data, _init| {
        let mut data = data.lock().unwrap();

        match req {
            wl_data_source::Request::Offer { mime_type } => {
                super::mimes::add(&mut data.mimes, mime_type)
            }
            wl_data_source::Request::SetActions { dnd_actions } => {
                if data.used || data.actions.is_some() {
                    object.post_error(
                        wl_data_source::Error::InvalidSource,
                        "actions already set or source used",
                    );
                } else if let WEnum::Value(actions) = dnd_actions {
                    data.actions = Some(actions);
                } else {
                    object.post_error(
                        wl_data_source::Error::InvalidActionMask,
                        "invalid source actions",
                    );
                }
            }
            _ => {}
        }
    }
);
tracked_requests!(
    wl_data_device::WlDataDevice,
    (),
    |s, dev, req, _ud, _init| {
        if let wl_data_device::Request::StartDrag {
            source,
            origin,
            serial,
            icon,
        } = req
        {
            s.start_dnd(dev, origin, source, icon, serial);
            return;
        }

        if let wl_data_device::Request::SetSelection {
            source: selected, ..
        } = req
            && !s.session.lock.locked()
            && s.focused
                .as_ref()
                .is_some_and(|f| f.id().same_client_as(&dev.id()))
        {
            if selected == s.selection.clipboard.source && s.selection.clipboard.x_text.is_none() {
                return;
            }

            if let Some(object) = &selected {
                let mut data = source(object).lock().unwrap();

                if data.extension.requested || data.actions.is_some() {
                    object.post_error(
                        wl_data_source::Error::InvalidSource,
                        "source reserved for drag and drop",
                    );
                    return;
                }

                if data.used {
                    dev.post_error(
                        wl_data_device::Error::UsedSource,
                        "data source already used",
                    );
                    return;
                }

                data.used = true;
            }

            if let Some(old) = s.selection.clipboard.source.take()
                && old.is_alive()
            {
                old.cancelled()
            }

            if let Some(old) = s.selection.clipboard.control.take() {
                old.cancel()
            }

            s.selection.clipboard.x_text = None;
            s.selection.clipboard.native_changed = true;
            s.selection.clipboard.source = selected;
            s.clipboard_focus();
            s.announce_controls();
        }
    }
);
requests!(
    wl_data_offer::WlDataOffer,
    Offer,
    |s, obj, req, offer, _init| {
        if let wl_data_offer::Request::Receive { mime_type, fd } = req
            && !s.session.lock.locked()
            && s.selection.clipboard.generation == offer.generation
            && s.focused
                .as_ref()
                .is_some_and(|f| f.id().same_client_as(&obj.id()))
            && let Some(owner) = &offer.owner
        {
            owner.send(&mime_type, fd, &mut s.selection.clipboard.writes)
        }
    }
);
impl Clipboard {
    pub(super) fn drag_device(&self, surface: &wl_surface::WlSurface) -> Option<&WlDataDevice> {
        self.devices
            .iter()
            .rev()
            .find(|device| device.is_alive() && device.id().same_client_as(&surface.id()))
    }

    /// Native text that X clients can request, excluding text imported from X itself.
    pub(crate) fn native_text(&self) -> Option<(Owner, String)> {
        let owner = self.owner()?;
        if matches!(owner, Owner::XText(_)) {
            return None;
        }
        let mimes = owner.mimes();
        let mime = ["text/plain;charset=utf-8", "text/plain"]
            .into_iter()
            .find(|t| mimes.iter().any(|m| m == t))?;

        Some((owner, mime.to_owned()))
    }

    pub(super) fn take_wl_source(&mut self) -> Option<WlDataSource> {
        self.source.take()
    }

    /// Who owns the selection now, if anyone.
    pub(super) fn owner(&self) -> Option<Owner> {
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

    fn offer(&self, dev: &WlDataDevice) {
        let Some(owner) = self.owner() else {
            dev.selection(None);
            return;
        };

        let (Some(client), Some(handle)) = (dev.client(), dev.handle().upgrade()) else {
            return;
        };

        if let Ok(offer) = client.create_resource::<wl_data_offer::WlDataOffer, _, State>(
            &handle.into(),
            dev.version(),
            Offer {
                owner: Some(owner.clone()),
                generation: self.generation,
            },
        ) {
            dev.data_offer(&offer);

            for mime in owner.mimes() {
                offer.offer(mime)
            }

            dev.selection(Some(&offer))
        }
    }
}

impl State {
    pub fn set_x_text(&mut self, text: Option<std::sync::Arc<[u8]>>) {
        if let Some(old) = self.selection.clipboard.source.take()
            && old.is_alive()
        {
            old.cancelled();
        }

        if let Some(old) = self.selection.clipboard.control.take() {
            old.cancel();
        }

        self.selection.clipboard.x_text = text;
        self.clipboard_focus();
        self.announce_controls();
    }

    pub fn clipboard_focus(&mut self) {
        self.selection.clipboard.generation = self.selection.clipboard.generation.wrapping_add(1);
        let locked = self.session.lock.locked();

        for d in &self.selection.clipboard.devices {
            if !d.is_alive() {
                continue;
            }

            if locked {
                d.selection(None);
            } else if self
                .focused
                .as_ref()
                .is_some_and(|f| f.id().same_client_as(&d.id()))
            {
                self.selection.clipboard.offer(d);
            }
        }
    }

    pub fn clipboard_cleanup(&mut self, policy_changed: bool) {
        // opt-switch: owner=lead since=2026-12-16
        if stilra_sys::opt!("wm-cleanup-skip-empty") && self.selection.clipboard.is_unused() {
            stilra_sys::opt_active!("wm-cleanup-skip-empty");
            return;
        }
        // Full executable checks belong on reload and use, never every frame.
        if policy_changed {
            self.selection
                .clipboard
                .controls
                .retain(|device| device.is_alive());
        }
        self.primary_cleanup(policy_changed);
        self.selection.clipboard.devices.retain(Resource::is_alive);

        if self
            .selection
            .clipboard
            .source
            .as_ref()
            .is_some_and(|s| !s.is_alive())
        {
            self.selection.clipboard.native_changed = true;
            self.selection.clipboard.source = None;
            self.clipboard_focus();
            self.announce_controls();
        }

        if self
            .selection
            .clipboard
            .control
            .as_ref()
            .is_some_and(|c| !c.is_alive() || (policy_changed && !c.authorized()))
        {
            self.selection.clipboard.native_changed = true;
            self.selection.clipboard.control = None;
            self.clipboard_focus();
            self.announce_controls();
        }
    }
}

#[cfg(feature = "unit-tests")]
mod native_text_tests;
