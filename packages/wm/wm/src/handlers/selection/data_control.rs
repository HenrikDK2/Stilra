//! Selection side shared by `ext_data_control_v1` and `zwlr_data_control_v1`.
//!
//! Both protocols are the same requests on different interfaces, so one macro implements them
//! (`ext_data_control.rs`, `wlr_data_control.rs` invoke it). Data-control clients are unfocused:
//! they see every selection and primary selection change and may set either at any time.
use super::primary_selection::PrimarySource;
use crate::handlers::*;
use std::{
    os::fd::{AsFd, OwnedFd},
    sync::{Arc, Mutex},
};

use wayland_server::backend::ObjectId;

/// The mime types a data-control source announced before it was set.
#[derive(Default)]
pub(super) struct SourceMimes(Mutex<Vec<String>>);

impl SourceMimes {
    pub(super) fn add(&self, mime: String) {
        super::mimes::add(&mut lock(&self.0), mime);
    }

    pub(super) fn has(&self, mime: &str) -> bool {
        lock(&self.0).iter().any(|offered| offered == mime)
    }

    pub(super) fn list(&self) -> Vec<String> {
        lock(&self.0).clone()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A data-control source of either protocol.
pub(crate) trait ControlSource: Send + Sync {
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

/// A data-control device of either protocol.
pub(crate) trait ControlDevice: Send + Sync {
    fn is_alive(&self) -> bool;

    /// Offers the current selection, or announces that there is none.
    fn announce(&self, owner: Option<&Owner>);

    /// Offers the current primary selection, or announces that there is none. Ignored for
    /// devices of a protocol version without primary selection.
    fn announce_primary(&self, owner: Option<&Owner>);
}

/// Who holds the selection; offers keep the owner they were made for.
#[derive(Clone)]
pub(crate) enum Owner {
    Wl(wl_data_source::WlDataSource),
    Control(Arc<dyn ControlSource>),
    /// A `zwp_primary_selection_source_v1`.
    Primary(PrimarySource),
    /// Text copied in an X11 client.
    XText(Arc<[u8]>),
}

const TEXT_MIMES: [&str; 2] = ["text/plain;charset=utf-8", "text/plain"];

impl Owner {
    pub(crate) fn mimes(&self) -> Vec<String> {
        match self {
            Self::Wl(source) => lock(super::dnd::source(source)).mimes.clone(),
            Self::Control(source) => source.mimes(),
            Self::Primary(source) => source
                .data::<Mutex<Vec<String>>>()
                .map(|mimes| lock(mimes).clone())
                .unwrap_or_default(),
            Self::XText(_) => TEXT_MIMES.map(str::to_owned).to_vec(),
        }
    }

    fn offers(&self, mime: &str) -> bool {
        match self {
            Self::Wl(source) => lock(super::dnd::source(source))
                .mimes
                .iter()
                .any(|offered| offered == mime),
            Self::Control(source) => source.offers(mime),
            Self::Primary(source) => source
                .data::<Mutex<Vec<String>>>()
                .is_some_and(|mimes| lock(mimes).iter().any(|offered| offered == mime)),
            Self::XText(_) => TEXT_MIMES.contains(&mime),
        }
    }

    /// Asks the owner to write `mime` into `fd`; ignored when it does not offer `mime`.
    pub(crate) fn send(
        &self,
        mime: &str,
        fd: OwnedFd,
        writes: &mut Vec<(std::fs::File, Arc<[u8]>)>,
    ) {
        if !self.offers(mime) {
            return;
        }

        match self {
            Self::Wl(source) if source.is_alive() => source.send(mime.to_owned(), fd.as_fd()),
            Self::Control(source) if source.is_alive() => source.send(mime, fd),
            Self::Primary(source) if source.is_alive() => source.send(mime.to_owned(), fd.as_fd()),
            Self::XText(text) => writes.push((fd.into(), text.clone())),
            _ => {}
        }
    }
}

impl State {
    /// Tells every data-control device the selection changed.
    pub(crate) fn announce_controls(&mut self) {
        self.clipboard.controls.retain(|device| device.is_alive());

        let owner = self.clipboard.owner();

        for device in &self.clipboard.controls {
            device.announce(owner.as_ref());
        }
    }

    /// A data-control client set (or, with `None`, cleared) the selection.
    pub(crate) fn control_select(&mut self, source: Option<Arc<dyn ControlSource>>) {
        let current = self.clipboard.control.as_ref().map(|c| c.id());

        if source.is_some() && source.as_ref().map(|c| c.id()) == current {
            return;
        }

        if source.is_none() && self.clipboard.owner().is_none() {
            return;
        }

        if let Some(old) = self.clipboard.take_wl_source()
            && old.is_alive()
        {
            old.cancelled();
        }

        if let Some(old) = self.clipboard.control.take() {
            old.cancel();
        }

        self.clipboard.x_text = None;
        self.clipboard.native_changed = true;
        self.clipboard.control = source;
        self.clipboard_focus();
        self.announce_controls();
    }
}

/// Implements one data-control protocol: globals, requests, and the two traits.
/// Arguments: manager, device, source and offer modules, then their interface types.
macro_rules! control_protocol {
    ($manager:ident::$Manager:ident, $device:ident::$Device:ident,
     $source:ident::$Source:ident, $offer:ident::$Offer:ident,
     primary since $primary_since:expr) => {
        use crate::capture::policy::access;
        global_impl!(
            $manager::$Manager,
            |_state, _object| {},
            visible = access::clipboard
        );

        requests!($manager::$Manager, (), |s, _obj, req, _ud, init| {
            match req {
                $manager::Request::CreateDataSource { id } => {
                    init.init(id, SourceMimes::default());
                }
                $manager::Request::GetDataDevice { id, .. } => {
                    let device = init.init(id, ());
                    if !access::can_manage(&device) {
                        if !device.client().as_ref().is_some_and(access::clipboard) {
                            device.finished();
                        }
                        return;
                    }
                    device.announce(s.clipboard.owner().as_ref());
                    device.announce_primary(s.clipboard.primary.owner().as_ref());
                    s.clipboard.controls.push(Box::new(device));
                }
                _ => {}
            }
        });

        requests!(
            $source::$Source,
            SourceMimes,
            |_s, source, req, mimes, _init| {
                if let $source::Request::Offer { mime_type } = req
                    && access::can_publish(source, &mime_type)
                {
                    mimes.add(mime_type);
                }
            }
        );

        requests!($device::$Device, (), |s, device, req, _ud, _init| {
            let manager = access::can_manage(device);
            match req {
                $device::Request::SetSelection { source } => {
                    if !manager
                        && !source.as_ref().is_some_and(|s| {
                            access::can_publish(device, "image/png") && s.mimes() == ["image/png"]
                        })
                    {
                        return;
                    }
                    s.control_select(
                        source.map(|source| Arc::new(source) as Arc<dyn ControlSource>),
                    );
                }
                $device::Request::SetPrimarySelection { source } if manager => {
                    s.control_select_primary(
                        source.map(|source| Arc::new(source) as Arc<dyn ControlSource>),
                    );
                }
                _ => {}
            }
        });

        /// Creates an offer on `device` carrying `owner`'s mime types; `data_offer` goes first.
        fn make_offer(device: &$device::$Device, owner: &Owner) -> Option<$offer::$Offer> {
            let (client, handle) = (device.client()?, device.handle().upgrade()?);

            let offer = client
                .create_resource::<$offer::$Offer, _, State>(
                    &handle.into(),
                    device.version(),
                    Some(owner.clone()),
                )
                .ok()?;

            device.data_offer(&offer);

            for mime in owner.mimes() {
                offer.offer(mime);
            }

            Some(offer)
        }

        requests!(
            $offer::$Offer,
            Option<Owner>,
            |s, offer, req, owner, _init| {
                if let $offer::Request::Receive { mime_type, fd } = req
                    && access::can_manage(offer)
                    && let Some(owner) = owner
                {
                    owner.send(&mime_type, fd, &mut s.clipboard.writes);
                }
            }
        );

        impl ControlSource for $source::$Source {
            fn id(&self) -> ObjectId {
                Resource::id(self)
            }

            fn is_alive(&self) -> bool {
                Resource::is_alive(self)
            }

            fn authorized(&self) -> bool {
                self.client().as_ref().is_some_and(access::clipboard)
            }

            fn mimes(&self) -> Vec<String> {
                self.data::<SourceMimes>()
                    .filter(|_| self.authorized())
                    .map(SourceMimes::list)
                    .unwrap_or_default()
            }

            fn offers(&self, mime: &str) -> bool {
                self.authorized()
                    && self
                        .data::<SourceMimes>()
                        .is_some_and(|mimes| mimes.has(mime))
            }

            fn send(&self, mime: &str, fd: std::os::fd::OwnedFd) {
                if access::can_publish(self, mime) {
                    $source::$Source::send(self, mime.to_owned(), std::os::fd::AsFd::as_fd(&fd));
                }
            }

            fn cancel(&self) {
                self.cancelled();
            }
        }

        impl ControlDevice for $device::$Device {
            fn is_alive(&self) -> bool {
                Resource::is_alive(self) && access::can_manage(self)
            }

            fn announce(&self, owner: Option<&Owner>) {
                match owner {
                    None => self.selection(None),
                    Some(owner) => {
                        if let Some(offer) = make_offer(self, owner) {
                            self.selection(Some(&offer));
                        }
                    }
                }
            }

            fn announce_primary(&self, owner: Option<&Owner>) {
                if self.version() < $primary_since {
                    return;
                }

                match owner {
                    None => self.primary_selection(None),
                    Some(owner) => {
                        if let Some(offer) = make_offer(self, owner) {
                            self.primary_selection(Some(&offer));
                        }
                    }
                }
            }
        }
    };
}

pub(super) use control_protocol;
