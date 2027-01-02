//! `wl_data_source` and the clipboard's `wl_data_offer`. A drag reads the same sources.

use crate::data_control::OwnerData as _;
use crate::data_control::focus::Offer;
use crate::user_data::Data;
use std::sync::{Mutex, MutexGuard, PoisonError};
use wayland_server::protocol::wl_data_source::WlDataSource;
use wayland_server::protocol::{wl_data_offer, wl_data_source};
use wayland_server::{Resource, WEnum};
use wm_seat_model::mimes;
use wm_shell_model::selection::Source;

/// [`source`], locked. A panic under the lock leaves plain data behind, so poison is ignored.
pub fn lock_source(object: &WlDataSource) -> MutexGuard<'_, Source> {
    source(object)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

unbound!(Offer);
unbound!(Mutex<Source>);

/// What `object` offers and how far it got.
pub fn source(object: &WlDataSource) -> &Mutex<Source> {
    object
        .data::<Data<Mutex<Source>>>()
        .expect("data source state")
}

tracked_requests!(
    wl_data_source::WlDataSource,
    Data<Mutex<Source>>,
    |_s, object, req, data, _init| {
        let mut data = data
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        match req {
            wl_data_source::Request::Offer { mime_type } => mimes::add(&mut data.mimes, mime_type),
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
