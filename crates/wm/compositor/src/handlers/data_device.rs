use super::*;
use std::{os::fd::AsFd, sync::Mutex};
use wl_data_device::WlDataDevice;
use wl_data_source::WlDataSource;
#[derive(Default)]
pub struct Clipboard {
    devices: Vec<WlDataDevice>,
    source: Option<WlDataSource>,
    generation: u64,
}
struct Offer {
    source: WlDataSource,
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
                if s.focused
                    .as_ref()
                    .is_some_and(|f| f.id().same_client_as(&dev.id()))
                {
                    s.clipboard.offer(&dev)
                }
                s.clipboard.devices.push(dev);
            }
            wl_data_device_manager::Request::CreateDataSource { id } => {
                init.init(id, Mutex::new(Vec::<String>::new()));
            }
            _ => {}
        }
    }
);
requests!(
    wl_data_source::WlDataSource,
    Mutex<Vec<String>>,
    |_s, _obj, req, mimes, _init| {
        if let wl_data_source::Request::Offer { mime_type } = req {
            mimes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(mime_type)
        }
    }
);
requests!(
    wl_data_device::WlDataDevice,
    (),
    |s, dev, req, _ud, _init| {
        if let wl_data_device::Request::SetSelection { source, .. } = req
            && s.focused
                .as_ref()
                .is_some_and(|f| f.id().same_client_as(&dev.id()))
        {
            if source == s.clipboard.source {
                return;
            }
            if let Some(old) = s.clipboard.source.take()
                && old.is_alive()
            {
                old.cancelled()
            }
            s.clipboard.source = source;
            s.clipboard_focus();
        }
    }
);
requests!(
    wl_data_offer::WlDataOffer,
    Offer,
    |s, obj, req, offer, _init| {
        if let wl_data_offer::Request::Receive { mime_type, fd } = req
            && s.clipboard.generation == offer.generation
            && offer.source.is_alive()
            && s.focused
                .as_ref()
                .is_some_and(|f| f.id().same_client_as(&obj.id()))
            && offer.source.data::<Mutex<Vec<String>>>().is_some_and(|m| {
                m.lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .contains(&mime_type)
            })
        {
            offer.source.send(mime_type, fd.as_fd())
        }
    }
);
impl Clipboard {
    fn offer(&self, dev: &WlDataDevice) {
        let Some(source) = self.source.as_ref().filter(|s| s.is_alive()) else {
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
                source: source.clone(),
                generation: self.generation,
            },
        ) {
            dev.data_offer(&offer);
            if let Some(mimes) = source.data::<Mutex<Vec<String>>>() {
                for mime in mimes
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .iter()
                {
                    offer.offer(mime.clone())
                }
            }
            dev.selection(Some(&offer))
        }
    }
}
impl State {
    pub fn clipboard_focus(&mut self) {
        self.clipboard.generation = self.clipboard.generation.wrapping_add(1);
        for d in &self.clipboard.devices {
            if d.is_alive()
                && self
                    .focused
                    .as_ref()
                    .is_some_and(|f| f.id().same_client_as(&d.id()))
            {
                self.clipboard.offer(d)
            }
        }
    }
    pub fn clipboard_cleanup(&mut self) {
        self.clipboard.devices.retain(Resource::is_alive);
        if self
            .clipboard
            .source
            .as_ref()
            .is_some_and(|s| !s.is_alive())
        {
            self.clipboard.source = None;
            self.clipboard_focus()
        }
    }
}
