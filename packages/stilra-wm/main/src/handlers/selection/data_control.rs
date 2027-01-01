//! Selection side shared by `ext_data_control_v1` and `zwlr_data_control_v1`.
//!
//! Both protocols are the same requests on different interfaces, so one macro implements them
//! (`ext_data_control.rs`, `wlr_data_control.rs` invoke it). Data-control clients are unfocused:
//! they see every selection and primary selection change and may set either at any time.
mod types;

use crate::prelude::*;
pub(crate) use types::OwnerData;
pub(super) use types::{ControlOffer, SourceMimes, accept_control_device};
#[cfg(feature = "unit-tests")]
pub(crate) use wm_shell_model::selection::MAX_PENDING_WRITES;
pub(crate) use wm_shell_model::selection::{ControlDevice, ControlSource, Owner};

use crate::handlers::*;
use std::sync::Arc;

/// Tells every data-control device the selection changed.
pub(crate) fn announce_controls(state: &mut State) {
    state
        .selection
        .clipboard
        .controls
        .retain(|device| device.is_alive());
    state.selection.clipboard.control_generation =
        state.selection.clipboard.control_generation.wrapping_add(1);

    let generation = state.selection.clipboard.control_generation;
    let owner = state.selection.clipboard.owner();

    for device in &state.selection.clipboard.controls {
        device.announce(owner.as_ref(), generation);
    }
}

/// A data-control client set (or, with `None`, cleared) the selection.
pub(crate) fn control_select(state: &mut State, source: Option<Arc<dyn ControlSource>>) {
    let current = state.selection.clipboard.control().map(|c| c.id());

    if source.is_some() && source.as_ref().map(|c| c.id()) == current {
        return;
    }

    if source.is_none() && state.selection.clipboard.owner().is_none() {
        return;
    }

    if let Some(old) = state.selection.clipboard.take_wl_source()
        && old.is_alive()
    {
        old.cancelled();
    }

    if let Some(old) = state.selection.clipboard.take_control() {
        old.cancel();
    }

    state.selection.clipboard.native_changed = true;
    state.selection.clipboard.set_control(source);
    state.clipboard_focus();
    announce_controls(state);
}

/// Implements one data-control protocol: globals, requests, and the two traits.
/// Arguments: manager, device, source and offer modules, then their interface types.
macro_rules! control_protocol {
    ($manager:ident::$Manager:ident, $device:ident::$Device:ident,
     $source:ident::$Source:ident, $offer:ident::$Offer:ident,
     primary since $primary_since:expr) => {
        use crate::capture::policy::access;
        use $crate::handlers::OwnerData;
        use $crate::handlers::selection::data_control::control_select;
        use $crate::handlers::selection::primary_selection::PrimaryControlState;
        global_impl!(
            $manager::$Manager,
            |_state, _object| {},
            visible = access::clipboard
        );

        requests!(
            $manager::$Manager,
            $crate::user_data::Data<()>,
            |s, _obj, req, _ud, init| {
                match req {
                    $manager::Request::CreateDataSource { id } => {
                        init.init(id, SourceMimes::default());
                    }
                    $manager::Request::GetDataDevice { id, .. } => {
                        let device = init.init(id, $crate::user_data::Data(()));
                        if !access::can_manage(&device) {
                            if !device.client().as_ref().is_some_and(access::clipboard) {
                                device.finished();
                            }
                            return;
                        }
                        if !super::data_control::accept_control_device(
                            &mut s.selection.clipboard.controls,
                            &device.id(),
                        ) {
                            device.finished();
                            return;
                        }
                        let device = DeviceObject(device);
                        device.announce(
                            s.selection.clipboard.owner().as_ref(),
                            s.selection.clipboard.control_generation,
                        );
                        device.announce_primary(
                            s.selection.clipboard.primary.owner().as_ref(),
                            s.selection.clipboard.primary.control_generation,
                        );
                        s.selection.clipboard.controls.push(Box::new(device));
                    }
                    _ => {}
                }
            }
        );

        tracked_requests!(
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

        tracked_requests!(
            $device::$Device,
            $crate::user_data::Data<()>,
            |s, device, req, _ud, _init| {
                let manager = access::can_manage(device);
                match req {
                    $device::Request::SetSelection { source } => {
                        if !manager
                            && !source.as_ref().is_some_and(|s| {
                                access::can_publish(device, "image/png")
                                    && SourceObject(s.clone()).mimes() == ["image/png"]
                            })
                        {
                            return;
                        }
                        control_select(
                            s,
                            source.map(|source| {
                                Arc::new(SourceObject(source)) as Arc<dyn ControlSource>
                            }),
                        );
                    }
                    $device::Request::SetPrimarySelection { source } if manager => {
                        s.control_select_primary(source.map(|source| {
                            Arc::new(SourceObject(source)) as Arc<dyn ControlSource>
                        }));
                    }
                    _ => {}
                }
            }
        );

        /// Creates an offer on `device` carrying `owner`'s mime types; `data_offer` goes first.
        fn make_offer(
            device: &$device::$Device,
            owner: &Owner,
            generation: u64,
            primary: bool,
        ) -> Option<$offer::$Offer> {
            let (client, handle) = (device.client()?, device.handle().upgrade()?);

            let offer = client
                .create_resource::<$offer::$Offer, _, State>(
                    &handle.into(),
                    device.version(),
                    super::data_control::ControlOffer {
                        owner: owner.clone(),
                        generation,
                        primary,
                    },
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
            super::data_control::ControlOffer,
            |s, offer, req, data, _init| {
                if let $offer::Request::Receive { mime_type, fd } = req
                    && access::can_manage(offer)
                {
                    data.receive(s, &mime_type, fd);
                }
            }
        );

        /// The protocol object behind the trait the selection holds.
        struct SourceObject($source::$Source);

        struct DeviceObject($device::$Device);

        impl ControlSource for SourceObject {
            fn id(&self) -> ObjectId {
                Resource::id(&self.0)
            }

            fn is_alive(&self) -> bool {
                Resource::is_alive(&self.0)
            }

            fn authorized(&self) -> bool {
                self.0.client().as_ref().is_some_and(access::clipboard)
            }

            fn mimes(&self) -> Vec<String> {
                self.0
                    .data::<SourceMimes>()
                    .filter(|_| self.authorized())
                    .map(SourceMimes::list)
                    .unwrap_or_default()
            }

            fn offers(&self, mime: &str) -> bool {
                self.authorized()
                    && self
                        .0
                        .data::<SourceMimes>()
                        .is_some_and(|mimes| mimes.has(mime))
            }

            fn send(&self, mime: &str, fd: std::os::fd::OwnedFd) {
                if access::can_publish(&self.0, mime) {
                    $source::$Source::send(&self.0, mime.to_owned(), std::os::fd::AsFd::as_fd(&fd));
                }
            }

            fn cancel(&self) {
                self.0.cancelled();
            }
        }

        impl ControlDevice for DeviceObject {
            fn is_alive(&self) -> bool {
                Resource::is_alive(&self.0) && access::can_manage(&self.0)
            }

            fn same_client(&self, id: &ObjectId) -> bool {
                Resource::id(&self.0).same_client_as(id)
            }

            fn announce(&self, owner: Option<&Owner>, generation: u64) {
                match owner {
                    None => self.0.selection(None),
                    Some(owner) => {
                        if let Some(offer) = make_offer(&self.0, owner, generation, false) {
                            self.0.selection(Some(&offer));
                        }
                    }
                }
            }

            fn announce_primary(&self, owner: Option<&Owner>, generation: u64) {
                if self.0.version() < $primary_since {
                    return;
                }

                match owner {
                    None => self.0.primary_selection(None),
                    Some(owner) => {
                        if let Some(offer) = make_offer(&self.0, owner, generation, true) {
                            self.0.primary_selection(Some(&offer));
                        }
                    }
                }
            }
        }
    };
}

pub(super) use control_protocol;
