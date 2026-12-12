mod caps;
mod commands;
pub(crate) use wm_input::{cursor_theme, hover};
pub(crate) mod input_devices;
pub(crate) mod key_delivery;
mod keymap;
pub(crate) use keymap::sealed_us_keymap;
pub(crate) mod layouts;
mod pass;
pub(crate) mod pointer;
pub(crate) mod seat;
use crate::{state::State, trace::Event};
pub use seat::Seat;
use wayland_server::protocol::wl_keyboard::WlKeyboard;

use wm_core::config::Combo;
pub(crate) use wm_input::NUM_LOCK_MODIFIER;
pub use wm_input::keyboard::release_window;
pub use wm_input::{KeyRoute, Keyboard};

impl State {
    pub fn change_focus(&mut self, id: Option<u32>) {
        // A window with a modal dialog hands its keyboard to the dialog.
        let id = id.map(|id| self.modal_child(id).unwrap_or(id));
        let target = id.and_then(|id| self.surfaces.iter().find(|s| s.id == id));
        let next = target.map(|s| s.obj.clone());

        if next == self.focused {
            return;
        }

        self.share.shortcuts.leaving_focus(next.as_ref());
        self.seat.handlers.recorder.leave();
        self.profile_focus_change(id);
        self.foreign.changed();
        self.panel.dirty = true;
        self.x.focus.change(target.and_then(|s| s.x.window));
        self.serial = self.serial.wrapping_add(1);
        wm_input::keyboard::move_focus(
            &self.seat.keyboards,
            self.serial,
            self.seat.mods,
            self.focused.as_ref(),
            next.as_ref(),
        );
        self.x.windows_changed = true;
        self.focused = next;
        self.input_lock_focus();
        self.ime_focus();
        self.clipboard_focus();
        self.primary_focus();
        self.trace
            .push(Event::Number("focus", id.unwrap_or(0).into()));
    }

    pub fn reset_input(&mut self) {
        self.finish_overview(true);

        if self.seat.routes.contains(&KeyRoute::Pass) {
            for i in 0..self.seat.pressed.len() {
                if self.seat.routes[i] == KeyRoute::Pass {
                    self.release_pass(0, i as u32);
                }
            }
        }

        self.portal_shortcuts_release_all();
        self.seat.pressed.fill(false);
        self.seat.routes.fill(KeyRoute::Focus);

        // Caps Lock is a toggle, not a held key: it survives the reset.
        self.modifiers([0, 0, self.seat.mods[2], 0]);
        self.update_tile_preview_key();
    }

    /// Recomputes the depressed modifier mask when `key` is a modifier key.
    fn update_modifiers(&mut self, key: u32) {
        if let Some(mods) = self.seat.held_modifiers(key) {
            self.modifiers(mods)
        }

        if self.seat.keys.tile_drag_key == Some(key) {
            self.update_tile_preview_key();
        }

        if let Some(mods) = self.seat.caps_toggled(key) {
            self.modifiers(mods);
        }
    }

    pub(crate) fn set_num_lock(&mut self, enabled: bool) {
        if self.share.shortcuts.num_lock_led == Some(enabled) {
            return;
        }

        self.share.shortcuts.num_lock_led = Some(enabled);
        self.modifiers(self.seat.mods);
    }

    pub fn key(&mut self, time: u32, key: u32, down: bool) {
        let id = self.trace.next_input_id();
        self.key_from_device(time, key, down, id, None);
    }

    pub(crate) fn key_from_device(
        &mut self,
        time: u32,
        key: u32,
        down: bool,
        id: wm_core::trace::InputId,
        source: Option<u64>,
    ) {
        let dispatch = stilra_trace::profile::span!(
            "key-dispatch",
            [
                u64::from(time),
                id.value(),
                u64::from(down),
                source.unwrap_or(0)
            ]
        );

        if let Some(dispatch) = &dispatch {
            self.profile_dispatch_delay(id, dispatch);
        }

        self.note_input();
        self.trace.key(id, down);
        let i = key as usize;

        if i >= self.seat.pressed.len() {
            return;
        }

        if !self.session_lock.locked() {
            self.pass_xkey(time, key, down);
        }

        self.seat.pressed[i] = down;
        self.update_modifiers(key);
        self.indicator_modifiers(self.seat.mods[0]);

        if !down {
            self.portal_shortcut_release(time, key);
        }

        if self.dnd_key(key, down) {
            return;
        }

        if self.overview_key(key, down) {
            self.seat.routes[i] = KeyRoute::Binding;
            return;
        }

        if !down {
            match std::mem::take(&mut self.seat.routes[i]) {
                KeyRoute::Binding => return,
                KeyRoute::Pass => {
                    self.release_pass(time, key);
                    return;
                }
                KeyRoute::ReloadedFocus => return self.release_reloaded_focus(time, key),
                KeyRoute::Focus => {}
            }
        }

        if down && key == 1 && self.cancel_tile_preview() {
            self.seat.routes[i] = KeyRoute::Binding;
            return;
        }

        let combo = Combo {
            modifiers: wm_core::keymap::Mods::from_xkb(self.seat.mods[0]),
            key,
        };

        // A shortcut inhibitor on the focused surface takes every key, global keys included.
        let shortcuts = down && !self.shortcuts_inhibited();
        let action = shortcuts
            .then(|| self.seat.keys.action(self.seat.binding(), combo))
            .flatten();
        if down
            && (self.seat.routes[i] == KeyRoute::Pass
                || (shortcuts
                    && !self.seat.keys.pass.is_empty()
                    && self.pass_press(time, combo, action.is_some())))
        {
            self.seat.routes[i] = KeyRoute::Pass;
            return;
        }

        if down && key == 1 && self.dismiss_innermost_popup() {
            self.seat.routes[i] = KeyRoute::Binding;
            return;
        }

        if let Some(action) = action {
            self.seat.routes[i] = KeyRoute::Binding;
            self.focus_by_keyboard();
            self.execute(action);
            self.focus_by_other();
            self.trace.push(Event::Action(action.name()));
            return;
        }

        // No wm action: a portal GlobalShortcuts trigger may own the combo.
        if shortcuts && self.global_shortcut_press(time, combo) {
            self.seat.routes[i] = KeyRoute::Binding;
            return;
        }

        // An input method with a keyboard grab takes the key instead of the focused client.
        if self.ime_grab_key(time, key, down) {
            return;
        }

        if shortcuts {
            self.focused_shortcut_key(time, combo);
        }
        self.deliver_key(time, key, down, id, dispatch.as_ref());
    }
}
