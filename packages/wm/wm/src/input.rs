mod caps;
mod commands;
pub(crate) use wm_input::{cursor_theme, hover};
pub(crate) mod input_devices;
pub(crate) mod key_delivery;
mod keymap;
pub(crate) use keymap::sealed_us_keymap;
pub(crate) mod layouts;
pub(crate) mod ownership;
mod pass;
pub(crate) mod pointer;
pub(crate) mod seat;
use crate::{state::State, trace::Event};
pub use seat::Seat;
use wayland_server::protocol::wl_keyboard::WlKeyboard;
use wm_input::keyboard::KeyLane;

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
        let x_window = target.and_then(|s| s.x.window);
        self.change_xfocus(x_window);
        self.serial = self.serial.wrapping_add(1);
        wm_input::keyboard::move_focus(
            &mut self.seat.keyboards,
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
        let seen = self.idle.input_seen;
        let locked = self.seat.mods[2];
        self.cancel_input_drag();
        self.finish_overview(true);
        // Queued keys have not reached Xwayland. Drop them before releasing
        // actual delivered holds, while retaining the focus acknowledgement.
        let pending = self.x.focus.window;
        let generation = self.x.focus.generation();
        self.discard_xkeys();
        self.x.focus.finish();
        self.retire_sources(0, |_| true);
        self.release_delivered_keys();
        self.refresh_virtual_input(crate::handlers::VirtualRefresh::Lock);
        self.reset_input_devices();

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
        self.modifiers([0, 0, locked, 0]);
        self.update_tile_preview_key();
        if self.x.focus.generation() == generation && self.x.focus.window.is_none() {
            self.x.focus.window = pending;
        }
        self.idle.input_seen = seen;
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
        self.source_key((time, key, down), ownership::Source::Backend, (id, source));
    }

    fn dispatch_key(
        &mut self,
        (time, key, down): (u32, u32, bool),
        lane: KeyLane,
        (id, source): (wm_core::trace::InputId, Option<u64>),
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

        self.trace.key(id, down);
        if lane == KeyLane::Forwarded {
            if !down || !self.dnd_key(key, true) {
                self.deliver_key((time, key, down), lane, id, dispatch.as_ref());
            }
            return;
        }

        if !self.session_lock.locked() {
            self.pass_xkey(time, key, down);
        }

        if !down {
            return self.release_key(time, key, id, dispatch.as_ref());
        }
        if self.dnd_key(key, true) {
            return;
        }
        if self.overview_key(key, true) {
            self.seat.routes[key as usize] = KeyRoute::Binding;
            return;
        }
        self.press_key(time, key, id, dispatch.as_ref());
    }

    fn release_key(
        &mut self,
        time: u32,
        key: u32,
        id: wm_core::trace::InputId,
        dispatch: Option<&stilra_trace::profile::Span>,
    ) {
        self.portal_shortcut_release(time, key);
        // An upstream release must reach its IME even while a forwarded copy
        // remains held at the client, or the method cannot forward that release.
        if self.ime_grab_key(time, key, false) {
            self.seat.routes[key as usize] = KeyRoute::Focus;
            return;
        }
        if self.overview_key(key, false) {
            self.seat.routes[key as usize] = KeyRoute::Binding;
            return;
        }
        match std::mem::take(&mut self.seat.routes[key as usize]) {
            KeyRoute::Binding => {}
            KeyRoute::Pass => self.release_pass(time, key),
            KeyRoute::ReloadedFocus | KeyRoute::Focus => {
                self.deliver_key((time, key, false), KeyLane::Seat, id, dispatch);
            }
        }
    }

    fn press_key(
        &mut self,
        time: u32,
        key: u32,
        id: wm_core::trace::InputId,
        dispatch: Option<&stilra_trace::profile::Span>,
    ) {
        let i = key as usize;
        if key == 1 && self.cancel_tile_preview() {
            self.seat.routes[i] = KeyRoute::Binding;
            return;
        }

        let combo = Combo {
            modifiers: wm_core::keymap::Mods::from_xkb(self.seat.mods[0]),
            key,
        };

        // A shortcut inhibitor on the focused surface takes every key, global keys included.
        let shortcuts = !self.shortcuts_inhibited();
        let action = shortcuts
            .then(|| self.seat.keys.action(self.seat.binding(), combo))
            .flatten();
        if self.seat.routes[i] == KeyRoute::Pass
            || (shortcuts
                && !self.seat.keys.pass.is_empty()
                && self.pass_press(time, combo, action.is_some()))
        {
            self.seat.routes[i] = KeyRoute::Pass;
            return;
        }

        if key == 1 && self.dismiss_innermost_popup() {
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
        if self.ime_grab_key(time, key, true) {
            return;
        }

        if shortcuts {
            self.focused_shortcut_key(time, combo);
        }
        self.deliver_key((time, key, true), KeyLane::Seat, id, dispatch);
    }
}
