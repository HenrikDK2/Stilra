//! One source ledger for hardware, decoded devices and authorized virtual input.
use super::*;
use crate::capture::policy::access;
use wayland_protocols_misc::zwp_virtual_keyboard_v1::server::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1;
use wayland_protocols_wlr::virtual_pointer::v1::server::zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1;
use wayland_server::{Resource, protocol::wl_pointer::ButtonState};
use wm_input::{keyboard::KeyLane, ownership::Owners};

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Source {
    Backend,
    Routed(usize),
    Keyboard(ZwpVirtualKeyboardV1),
    Pointer(ZwlrVirtualPointerV1),
}

/// Why virtual input is checked, and so which devices lose what they hold.
#[derive(Clone, Copy)]
pub(crate) enum Refresh {
    Disconnected,
    Policy,
    Lock,
}

impl Refresh {
    pub(crate) fn expires(&self, device: &impl Resource) -> bool {
        match self {
            Self::Disconnected => !device.is_alive(),
            Self::Policy => !device.client().as_ref().is_some_and(access::virtual_input),
            Self::Lock => true,
        }
    }
}

impl Source {
    pub(crate) fn expires(&self, reason: Refresh) -> bool {
        match self {
            Self::Keyboard(device) => reason.expires(device),
            Self::Pointer(device) => reason.expires(device),
            _ => false,
        }
    }
}

#[derive(Default)]
pub(crate) struct Ownership {
    pub keys: Owners<Source, KeyLane>,
    pub buttons: Owners<Source, ()>,
}

impl State {
    pub fn pointer_button(&mut self, time: u32, button: u32, state: ButtonState) {
        self.pointer_button_from_device(time, button, state, None);
    }

    pub(crate) fn pointer_button_from_device(
        &mut self,
        time: u32,
        button: u32,
        state: ButtonState,
        timestamp: Option<u64>,
    ) {
        self.flush_hover_focus();
        self.source_button((time, button, state), Source::Backend, timestamp);
    }

    pub(crate) fn source_key(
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

    pub(crate) fn source_button(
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

    pub(crate) fn retire_sources(&mut self, time: u32, matches: impl Fn(&Source) -> bool) {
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
