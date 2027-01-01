use super::data_control::OwnerData;
use super::data_control::announce_controls;
use super::dnd::source;
use crate::handlers::selection::dnd::DndState as _;
use crate::handlers::selection::primary_selection::PrimaryControlState as _;
use crate::handlers::*;
use crate::state::lifecycle::cleanup::LifecycleCleanupState as _;
use crate::user_data::Data;
use std::sync::Mutex;
use wl_data_device::WlDataDevice;
use wm_shell_model::selection::Clipboard;
use wm_shell_model::selection::Owner;
use wm_shell_model::selection::Source;
struct Offer {
    owner: Option<Owner>,
    generation: u64,
}

unbound!(Offer);
global!(wl_data_device_manager::WlDataDeviceManager);
requests!(
    wl_data_device_manager::WlDataDeviceManager,
    Data<()>,
    |s, _obj, req, _ud, init| {
        match req {
            wl_data_device_manager::Request::GetDataDevice { id, .. } => {
                let dev = init.init(id, Data(()));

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
                init.init(id, Data(Mutex::new(Source::default())));
            }
            _ => {}
        }
    }
);
tracked_requests!(
    wl_data_source::WlDataSource,
    Data<Mutex<Source>>,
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
    Data<()>,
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
            if selected.as_ref() == s.selection.clipboard.source()
                && s.selection.clipboard.x_text().is_none()
            {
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

            if let Some(old) = s.selection.clipboard.take_wl_source()
                && old.is_alive()
            {
                old.cancelled()
            }

            if let Some(old) = s.selection.clipboard.take_control() {
                old.cancel()
            }

            s.selection.clipboard.native_changed = true;
            s.selection.clipboard.set_source(selected);
            s.clipboard_focus();
            announce_controls(s);
        }
    }
);
requests!(
    wl_data_offer::WlDataOffer,
    Offer,
    |s, obj, req, offer, _init| {
        if let wl_data_offer::Request::Receive { mime_type, fd } = req
            && !s.session.lock.locked()
            && s.selection.clipboard.generation() == offer.generation
            && s.focused
                .as_ref()
                .is_some_and(|f| f.id().same_client_as(&obj.id()))
            && let Some(owner) = &offer.owner
        {
            owner.send(&mime_type, fd, &mut s.selection.clipboard.writes)
        }
    }
);
/// The clipboard behaviour that creates protocol objects or reads their user data.
pub(crate) trait ClipboardData {
    /// Native text that X clients can request, excluding text imported from X itself.
    fn native_text(&self) -> Option<(Owner, String)>;
    fn offer(&self, dev: &WlDataDevice);
}

impl ClipboardData for Clipboard {
    fn native_text(&self) -> Option<(Owner, String)> {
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
                generation: self.generation(),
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

pub(crate) trait DataDeviceState {
    fn set_x_text(&mut self, text: Option<std::sync::Arc<[u8]>>);

    fn clipboard_focus(&mut self);

    fn clipboard_cleanup(&mut self, policy_changed: bool);
}

impl DataDeviceState for State {
    fn set_x_text(&mut self, text: Option<std::sync::Arc<[u8]>>) {
        if let Some(old) = self.selection.clipboard.take_wl_source()
            && old.is_alive()
        {
            old.cancelled();
        }

        if let Some(old) = self.selection.clipboard.take_control() {
            old.cancel();
        }

        self.selection.clipboard.set_x_text(text);
        self.clipboard_focus();
        announce_controls(self);
    }

    fn clipboard_focus(&mut self) {
        self.selection.clipboard.next_generation();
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

    fn clipboard_cleanup(&mut self, policy_changed: bool) {
        if self.selection.clipboard.is_unused() {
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
            .source()
            .is_some_and(|s| !s.is_alive())
        {
            self.selection.clipboard.native_changed = true;
            self.selection.clipboard.set_source(None);
            self.clipboard_focus();
            announce_controls(self);
        }

        if self
            .selection
            .clipboard
            .control()
            .is_some_and(|c| !c.is_alive() || (policy_changed && !c.authorized()))
        {
            self.selection.clipboard.native_changed = true;
            self.selection.clipboard.set_control(None);
            self.clipboard_focus();
            announce_controls(self);
        }
    }
}

#[cfg(feature = "unit-tests")]
mod native_text_tests;
