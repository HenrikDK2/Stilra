//! One source ledger for hardware, decoded devices and authorized virtual input.
use super::*;
use crate::drag::preview::DragPreviewState as _;
use crate::input::key_event::KeyDispatch;
use crate::input::key_event::KeyEventStateParent as _;
use crate::input::keymap::KeymapStateParent as _;
use crate::input::pointer::button::PointerButtonState as _;
use crate::input::pointer::follow::PointerFollowState as _;
use crate::window_management::indicator::IndicatorArrangeState as _;
use crate::{capture::policy::access, handlers::seat::input_method::ImeGrab as _};
use wayland_server::{Resource, protocol::wl_pointer::ButtonState};
use wm_idle::evaluate::IdleEvaluateState as _;
use wm_input::keyboard::KeyLane;
use wm_input::route::KeyEvent;
pub(crate) use wm_seat_model::sources::{Refresh, Source};

/// Whether `reason` takes what `device` holds.
pub(crate) fn expires(reason: Refresh, device: &impl Resource) -> bool {
    match reason {
        Refresh::Disconnected => !device.is_alive(),
        Refresh::Policy => !device.client().as_ref().is_some_and(access::virtual_input),
        Refresh::Lock => true,
    }
}

pub(super) fn source_expires(source: &Source, reason: Refresh) -> bool {
    match source {
        Source::Keyboard(device) => expires(reason, device),
        Source::Pointer(device) => expires(reason, device),
        _ => false,
    }
}

pub trait OwnershipStateApi {
    fn pointer_button(&mut self, time: u32, button: u32, state: ButtonState);
}

impl OwnershipStateApi for State {
    fn pointer_button(&mut self, time: u32, button: u32, state: ButtonState) {
        self.pointer_button_from_device(time, button, state, None);
    }
}

pub(crate) trait OwnershipState {
    fn pointer_button_from_device(
        &mut self,
        time: u32,
        button: u32,
        state: ButtonState,
        timestamp: Option<u64>,
    );

    fn source_key(
        &mut self,
        event: (u32, u32, bool),
        owner: Source,
        profile: (wm_core::trace::InputId, Option<u64>),
        num_lock: Option<bool>,
    );

    fn source_button(
        &mut self,
        event: (u32, u32, ButtonState),
        owner: Source,
        timestamp: Option<u64>,
    );

    fn retire_sources(&mut self, time: u32, matches: impl Fn(&Source) -> bool);
}

impl OwnershipState for State {
    fn pointer_button_from_device(
        &mut self,
        time: u32,
        button: u32,
        state: ButtonState,
        timestamp: Option<u64>,
    ) {
        self.flush_hover_focus();
        self.source_button((time, button, state), Source::Backend, timestamp);
    }

    fn source_key(
        &mut self,
        event: (u32, u32, bool),
        owner: Source,
        profile: (wm_core::trace::InputId, Option<u64>),
        num_lock: Option<bool>,
    ) {
        self.flush_hover_focus();
        let (time, key, down) = event;
        let lane = match &owner {
            Source::Keyboard(device) if self.ime_forwarding(&device.id()) => KeyLane::Forwarded,
            _ => KeyLane::Seat,
        };
        let Some(change) = self
            .seat
            .handlers
            .ownership
            .keys
            .update(owner, key, down, lane)
        else {
            return;
        };
        let before = self.seat.mods;
        if let Some(enabled) = num_lock {
            self.consent.share.shortcuts.num_lock_led = Some(enabled);
        }
        self.note_input();
        if std::mem::replace(&mut self.seat.pressed[key as usize], change.pressed) != change.pressed
        {
            self.update_modifiers(key);
            self.indicator_modifiers(self.seat.mods[0]);
        }
        // A backend LED result can change even when another source already
        // owns the key. It joins this transaction without fabricating an edge.
        self.commit_modifiers(self.seat.mods);
        let delivery = if change.edge {
            self.dispatch_key(
                KeyEvent::new((time, key, down), before),
                change.lane,
                profile,
            )
        } else {
            KeyDispatch::Other
        };
        self.finish_key_modifiers(before, change.lane, delivery);
    }

    fn source_button(
        &mut self,
        event: (u32, u32, ButtonState),
        owner: Source,
        timestamp: Option<u64>,
    ) {
        self.flush_hover_focus();
        let (time, button, state) = event;
        let down = state == ButtonState::Pressed;
        let Some(change) = self
            .seat
            .handlers
            .ownership
            .buttons
            .update(owner, button, down, ())
        else {
            return;
        };
        self.note_input();
        if change.edge {
            self.dispatch_pointer_button(time, button, state, timestamp);
        }
    }

    fn retire_sources(&mut self, time: u32, matches: impl Fn(&Source) -> bool) {
        let keys = self.seat.handlers.ownership.keys.matching(&matches);
        let buttons = self.seat.handlers.ownership.buttons.matching(matches);
        let seen = self.session.idle.input_seen;
        for (key, source) in keys {
            let id = self.trace.next_input_id();
            self.source_key((time, key, false), source, (id, None), None);
        }
        for (button, source) in buttons {
            self.source_button((time, button, ButtonState::Released), source, None);
        }
        self.session.idle.input_seen = seen;
    }
}

trait ModifierState {
    /// Recomputes the depressed modifier mask when `key` is a modifier key.
    fn update_modifiers(&mut self, key: u32);
}

impl ModifierState for State {
    fn update_modifiers(&mut self, key: u32) {
        if let Some(mods) = self.seat.held_modifiers(key) {
            self.commit_modifiers(mods);
        }

        if self.seat.keys.tile_drag_key == Some(key) {
            self.update_tile_preview_key();
        }

        if let Some(mods) = self.seat.caps_toggled(key) {
            self.commit_modifiers(mods);
        }
    }
}
