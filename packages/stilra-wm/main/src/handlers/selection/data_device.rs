use super::data_control::announce_controls;
use super::data_control::focus::{ClipboardData as _, ClipboardFocusState as _};
use crate::handlers::selection::dnd::DndState as _;
use crate::handlers::*;
use crate::user_data::Data;
use std::sync::Mutex;
use wm_selection::clipboard::source;
#[cfg(feature = "unit-tests")]
use wm_shell_model::selection::Owner;
use wm_shell_model::selection::Source;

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
                init.init(id, wm_selection::Data(Mutex::new(Source::default())));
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
pub(crate) use wm_selection::upkeep;

#[cfg(feature = "unit-tests")]
mod native_text_tests;
