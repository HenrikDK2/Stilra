use super::*;
use std::{os::fd::AsFd, sync::Mutex};
use wl_data_device::WlDataDevice;
use wl_data_source::WlDataSource;
#[derive(Default)]
pub struct Clipboard {
    devices: Vec<WlDataDevice>,
    source: Option<WlDataSource>,
    generation: u64,
    pub native_changed: bool,
    pub x_text: Option<std::sync::Arc<[u8]>>,
    pub writes: Vec<(std::fs::File, std::sync::Arc<[u8]>)>,
}

struct Offer {
    source: Option<WlDataSource>,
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
            if source == s.clipboard.source && s.clipboard.x_text.is_none() {
                return;
            }

            if let Some(old) = s.clipboard.source.take()
                && old.is_alive()
            {
                old.cancelled()
            }

            s.clipboard.x_text = None;
            s.clipboard.native_changed = true;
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
            && s.focused
                .as_ref()
                .is_some_and(|f| f.id().same_client_as(&obj.id()))
        {
            if let Some(source) = offer.source.as_ref().filter(|o| o.is_alive())
                && source.data::<Mutex<Vec<String>>>().is_some_and(|m| {
                    m.lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .contains(&mime_type)
                })
            {
                source.send(mime_type, fd.as_fd())
            } else if offer.source.is_none()
                && matches!(
                    mime_type.as_str(),
                    "text/plain" | "text/plain;charset=utf-8"
                )
                && let Some(text) = &s.clipboard.x_text
            {
                s.clipboard.writes.push((fd.into(), text.clone()));
            }
        }
    }
);
impl Clipboard {
    pub fn native_text(&self) -> Option<(&WlDataSource, String)> {
        let source = self.source.as_ref().filter(|s| s.is_alive())?;
        let mimes = source.data::<Mutex<Vec<String>>>()?.lock().ok()?;
        let mime = ["text/plain;charset=utf-8", "text/plain"]
            .into_iter()
            .find(|t| mimes.iter().any(|m| m == t))?;

        Some((source, mime.to_owned()))
    }

    fn offer(&self, dev: &WlDataDevice) {
        let source = self.source.as_ref().filter(|s| s.is_alive());

        if source.is_none() && self.x_text.is_none() {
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
                source: source.cloned(),
                generation: self.generation,
            },
        ) {
            dev.data_offer(&offer);

            if let Some(mimes) = source.and_then(|s| s.data::<Mutex<Vec<String>>>()) {
                for mime in mimes
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .iter()
                {
                    offer.offer(mime.clone())
                }
            }

            if self.x_text.is_some() {
                offer.offer("text/plain;charset=utf-8".into());
                offer.offer("text/plain".into());
            }

            dev.selection(Some(&offer))
        }
    }
}

impl State {
    pub fn set_x_text(&mut self, text: Option<std::sync::Arc<[u8]>>) {
        if let Some(old) = self.clipboard.source.take()
            && old.is_alive()
        {
            old.cancelled();
        }

        self.clipboard.x_text = text;
        self.clipboard_focus();
    }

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
            self.clipboard.native_changed = true;
            self.clipboard.source = None;
            self.clipboard_focus()
        }
    }
}
