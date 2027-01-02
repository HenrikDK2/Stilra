use super::*;
use crate::drag::preview::DragPreviewState as _;
use crate::handlers::{seat::input_method::ImeGrab as _, selection::dnd::DndState as _};
use crate::input::key_event::KeyDispatch;
use crate::window_management::indicator::IndicatorArrangeState as _;
use crate::window_management::overview::OverviewControlState as _;
use wayland_server::protocol::wl_keyboard::WlKeyboard;
use wm_input::keyboard::KeyLane;

use std::fs::File;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_input::keymap::sealed_us_keymap;

pub trait KeymapStateApi {
    fn modifiers(&mut self, mods: [u32; 4]);

    fn init_keyboard(&self, keyboard: &WlKeyboard);

    fn set_keymap(&mut self, file: File, size: u32);
}

impl KeymapStateApi for State {
    fn modifiers(&mut self, mods: [u32; 4]) {
        if self.commit_modifiers(mods) {
            self.send_modifiers();
        }
    }

    fn init_keyboard(&self, keyboard: &WlKeyboard) {
        self.seat
            .init_keyboard(keyboard, self.serial, self.focused.as_ref());
    }

    fn set_keymap(&mut self, file: File, size: u32) {
        self.seat.keymap = file;
        self.seat.keymap_size = size;

        if self.seat.keyboard_layouts.is_none() {
            self.send_keymap();
        }
    }
}

pub(crate) trait KeymapState {
    fn source_modifiers(&mut self, mods: [u32; 4]);

    fn active_keymap(&self) -> (&File, u32);
}

impl KeymapState for State {
    fn source_modifiers(&mut self, mods: [u32; 4]) {
        self.seat.source_keyboard_group = mods[3];
        self.modifiers(mods);
    }

    fn active_keymap(&self) -> (&File, u32) {
        self.seat.active_keymap()
    }
}

pub(super) trait KeymapStateParent {
    /// Local state and interaction effects precede shortcut evaluation. Key
    /// delivery publishes the result afterward; standalone updates publish now.
    fn commit_modifiers(&mut self, mods: [u32; 4]) -> bool;

    fn finish_key_modifiers(&mut self, before: [u32; 4], lane: KeyLane, delivery: KeyDispatch);

    fn send_modifiers(&mut self);

    fn send_keymap(&self);
}

impl KeymapStateParent for State {
    fn commit_modifiers(&mut self, mods: [u32; 4]) -> bool {
        let mods = self
            .seat
            .effective_mods(mods, self.consent.share.shortcuts.num_lock_led);

        if self.seat.mods == mods {
            return false;
        }

        let before = self.seat.mods[0];
        self.seat.mods = mods;
        self.update_dnd_modifiers();
        self.update_tile_preview_key();
        self.indicator_modifiers(mods[0]);

        if !self.session.lock.locked() {
            self.overview_modifiers(before, mods[0]);
        }
        true
    }

    fn finish_key_modifiers(&mut self, before: [u32; 4], lane: KeyLane, delivery: KeyDispatch) {
        let changed = before != self.seat.mods;
        let forwarded = lane == KeyLane::Forwarded && matches!(delivery, KeyDispatch::Focused);
        if !changed && !forwarded {
            return;
        }
        self.serial = self.serial.wrapping_add(1);
        if !matches!(delivery, KeyDispatch::FocusHeld) {
            self.seat.send_modifiers(self.serial, self.focused.as_ref());
        }
        if changed && !matches!(delivery, KeyDispatch::Grabbed) {
            self.ime_grab_modifiers();
        }
    }

    fn send_modifiers(&mut self) {
        self.serial = self.serial.wrapping_add(1);
        self.seat.send_modifiers(self.serial, self.focused.as_ref());
        self.ime_grab_modifiers();
    }

    fn send_keymap(&self) {
        self.seat.send_keymap();
        self.ime_grab_keymap();
    }
}
