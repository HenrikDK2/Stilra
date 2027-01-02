use crate::Data;
use crate::dnd_contract::update_dnd_cursor;
use crate::dnd_contract::{DragOfferDevice, DragOfferOps};
use std::{os::fd::AsFd, sync::Mutex};
use wayland_server::protocol::*;
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, Resource, WEnum};
use wl_data_device::WlDataDevice;
use wl_data_device_manager::DndAction;
use wl_data_offer::WlDataOffer;
use wl_data_source::WlDataSource;
use wm_core_api::keymap::{CTRL, SHIFT};
use wm_state::State;

#[derive(PartialEq, Eq)]
enum Phase {
    Hover,
    Left,
    Dropped,
    Finished,
}

pub struct DragOffer {
    source: WlDataSource,
    phase: Phase,
    accepted: bool,
    action: DndAction,
    target_actions: DndAction,
    preferred: DndAction,
}

unbound!(std::sync::Mutex<DragOffer>);

impl DragOfferOps for WlDataOffer {
    fn drag_action(&self) -> DndAction {
        DragOffer::action(self)
    }

    fn drag_drop(&self) -> bool {
        DragOffer::drop(self)
    }

    fn drag_leave(&self) {
        DragOffer::leave(self);
    }

    fn drag_modifiers(&self, modifiers: u32) {
        DragOffer::modifiers(self, modifiers);
    }
}

impl DragOfferDevice for WlDataDevice {
    fn create_drag_offer(&self, source: &WlDataSource) -> Option<WlDataOffer> {
        DragOffer::create(self, source)
    }
}

impl DragOffer {
    /// The offer record; `None` for a data offer that carries no drag.
    fn state(object: &WlDataOffer) -> Option<std::sync::MutexGuard<'_, Self>> {
        let data = object.data::<Data<Mutex<DragOffer>>>()?;
        Some(
            data.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    fn action(object: &WlDataOffer) -> DndAction {
        Self::state(object)
            .filter(|offer| offer.accepted)
            .map_or(DndAction::empty(), |offer| offer.action)
    }

    fn actions(&self) -> DndAction {
        crate::clipboard::source(&self.source)
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .actions
            .unwrap_or(DndAction::Copy)
    }

    fn offers(&self, mime: &str) -> bool {
        crate::clipboard::source(&self.source)
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .mimes
            .iter()
            .any(|entry| entry == mime)
    }

    fn create(device: &WlDataDevice, source: &WlDataSource) -> Option<WlDataOffer> {
        let client = device.client()?;
        let display = device.handle().upgrade()?.into();
        let offer = client
            .create_resource::<WlDataOffer, _, State>(
                &display,
                device.version(),
                Data(Mutex::new(Self {
                    source: source.clone(),
                    phase: Phase::Hover,
                    accepted: false,
                    target_actions: DndAction::empty(),
                    preferred: DndAction::empty(),
                    action: if device.version() < 3 {
                        DndAction::Copy
                    } else {
                        DndAction::empty()
                    },
                })),
            )
            .ok()?;
        device.data_offer(&offer);
        let source = crate::clipboard::source(source)
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        for mime in &source.mimes {
            offer.offer(mime.clone());
        }

        if offer.version() >= 3 {
            offer.source_actions(source.actions.unwrap_or(DndAction::Copy));
        }

        Some(offer)
    }

    fn drop(object: &WlDataOffer) -> bool {
        if !object.is_alive() {
            return false;
        }

        let Some(mut offer) = Self::state(object) else {
            return false;
        };

        if (object.version() >= 3 && !offer.accepted) || offer.action.is_empty() {
            return false;
        }

        offer.phase = Phase::Dropped;

        true
    }

    fn leave(object: &WlDataOffer) {
        if let Some(mut offer) = Self::state(object)
            && offer.phase == Phase::Hover
        {
            offer.phase = Phase::Left;
        }
    }

    fn complete(&mut self, success: bool) {
        if self.phase != Phase::Dropped {
            return;
        }

        // Both explicit destruction and backend cleanup can retire this offer.
        self.phase = Phase::Finished;
        if self.source.is_alive() && self.source.version() >= 3 {
            if success {
                self.source.dnd_finished();
            } else {
                self.source.cancelled();
            }
        }
    }

    fn choose(
        &mut self,
        object: &WlDataOffer,
        actions: WEnum<DndAction>,
        preferred: WEnum<DndAction>,
        modifiers: u32,
    ) {
        let WEnum::Value(actions) = actions else {
            object.post_error(
                wl_data_offer::Error::InvalidActionMask,
                "invalid target action mask",
            );
            return;
        };

        let WEnum::Value(preferred) = preferred else {
            object.post_error(
                wl_data_offer::Error::InvalidAction,
                "invalid preferred action",
            );
            return;
        };

        if preferred.bits().count_ones() > 1 || !actions.contains(preferred) {
            object.post_error(
                wl_data_offer::Error::InvalidAction,
                "invalid preferred action",
            );
            return;
        }

        self.target_actions = actions;
        self.preferred = preferred;
        self.negotiate(object, modifiers);
    }

    fn modifiers(object: &WlDataOffer, modifiers: u32) {
        if object.is_alive()
            && let Some(mut offer) = Self::state(object)
            && offer.phase == Phase::Hover
            && offer.source.is_alive()
            && object.version() >= 3
        {
            offer.negotiate(object, modifiers);
        }
    }

    fn negotiate(&mut self, object: &WlDataOffer, modifiers: u32) {
        let common = self.actions() & self.target_actions;

        let requested = if self.phase != Phase::Hover {
            DndAction::empty()
        } else if modifiers & CTRL != 0 {
            DndAction::Copy
        } else if modifiers & SHIFT != 0 {
            DndAction::Move
        } else {
            DndAction::empty()
        };
        let action = [
            requested,
            self.preferred,
            DndAction::Copy,
            DndAction::Move,
            DndAction::Ask,
        ]
        .into_iter()
        .find(|action| !action.is_empty() && common.contains(*action))
        .unwrap_or_else(DndAction::empty);

        if self.action != action {
            self.action = action;
            object.action(action);

            if self.source.version() >= 3 {
                self.source.action(action);
            }
        }
    }
}

impl Dispatch<wl_data_offer::WlDataOffer, Data<Mutex<DragOffer>>> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        object: &WlDataOffer,
        message: wl_data_offer::Request,
        data: &Data<Mutex<DragOffer>>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        wm_dispatch_base::pending::note(state, object, data, message.opcode());
        let mut offer = data
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        if !offer.source.is_alive() {
            return;
        }

        match message {
            wl_data_offer::Request::Accept { mime_type, .. } if offer.phase == Phase::Hover => {
                let mime = mime_type.filter(|mime| offer.offers(mime));
                offer.accepted = mime.is_some();
                offer.source.target(mime);
            }
            wl_data_offer::Request::Receive { mime_type, fd }
                if matches!(offer.phase, Phase::Hover | Phase::Dropped)
                    && offer.offers(&mime_type) =>
            {
                offer.source.send(mime_type, fd.as_fd());
            }

            wl_data_offer::Request::SetActions {
                dnd_actions,
                preferred_action,
            } if offer.phase == Phase::Hover
                || offer.phase == Phase::Dropped && offer.action == DndAction::Ask =>
            {
                offer.choose(object, dnd_actions, preferred_action, state.seat.mods[0]);
            }

            wl_data_offer::Request::Finish => {
                if offer.phase != Phase::Dropped
                    || offer.action == DndAction::Ask
                    || offer.action.is_empty()
                {
                    object.post_error(
                        wl_data_offer::Error::InvalidFinish,
                        "drop is not ready to finish",
                    );
                } else {
                    offer.complete(true);
                }
            }
            wl_data_offer::Request::Destroy => offer.complete(object.version() < 3),

            _ => {}
        }

        drop(offer);
        update_dnd_cursor(state);
    }

    fn destroyed(
        _: &mut Self,
        _: wayland_server::backend::ClientId,
        _: &WlDataOffer,
        data: &Data<Mutex<DragOffer>>,
    ) {
        // An inert resource has no reliable version. Only an explicit legacy
        // Destroy request can stand in for successful completion.
        data.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .complete(false);
    }
}
