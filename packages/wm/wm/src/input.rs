mod caps;
mod commands;
pub(crate) mod cursor_theme;
pub(crate) mod input_devices;
mod keymap;
pub(crate) use keymap::sealed_us_keymap;
pub(crate) mod layouts;
mod pass;
pub(crate) mod pointer;
use crate::{state::State, trace::Event};
use wayland_server::protocol::wl_surface::WlSurface;
use wayland_server::{
    Resource,
    protocol::wl_keyboard::{KeyState, WlKeyboard},
};

use wm_core::{
    config::Combo,
    keymap::{ALT, SHIFT, SUPER},
};

/// Evdev code of Caps Lock, which toggles the locked Lock modifier.
const KEY_CAPS_LOCK: u32 = 58;

/// Lock (Caps Lock) bit in `wl_keyboard.modifiers` masks.
const LOCK_MODIFIER: u32 = 1 << 1;

/// Mod2 is the real modifier for Num Lock.
pub(crate) const NUM_LOCK_MODIFIER: u32 = 1 << 4;

#[derive(Copy, Clone, Default, PartialEq, Eq)]
pub enum KeyRoute {
    #[default]
    Focus,
    ReloadedFocus,
    Binding,
    Pass,
}

pub struct Keyboard {
    pub object: WlKeyboard,
    pub(crate) focused_presses: [u64; 12],
    // Surface receiving each routed press. Allocated only for configured seats.
    recipients: Option<Box<[u32; 768]>>,
}

impl Keyboard {
    pub fn new(object: WlKeyboard, routing: bool) -> Self {
        Self {
            object,
            focused_presses: [0; 12],
            recipients: routing.then(|| Box::new([0; 768])),
        }
    }

    pub fn enable_routing(&mut self) {
        self.recipients.get_or_insert_with(|| Box::new([0; 768]));
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "quality backlog: group related parameters"
    )]
    fn deliver(
        &self,
        id: u32,
        focused: Option<&WlSurface>,
        mods: [u32; 4],
        serial: u32,
        event: (u32, u32, KeyState),
        trace: &mut crate::trace::Trace,
    ) {
        let (time, key, state) = event;

        if !focused.is_some_and(|s| self.object.id().same_client_as(&s.id())) {
            let [d, l, b, g] = mods;
            self.object.modifiers(serial, d, l, b, g);
            trace.push(Event::Number("pass", id.into()));
        }

        self.object.key(serial, time, key, state);
    }
}

pub fn release_window(
    keyboards: &mut [Keyboard],
    id: u32,
    serial: &mut u32,
    mods: [u32; 4],
    focused: Option<&WlSurface>,
    trace: &mut crate::trace::Trace,
) {
    for k in keyboards {
        if k.recipients.is_none() {
            continue;
        }

        for key in 0..768 {
            let slot = &mut k.recipients.as_mut().unwrap()[key];

            if *slot == id {
                *slot = 0;
                *serial = serial.wrapping_add(1);
                k.deliver(
                    id,
                    focused,
                    mods,
                    *serial,
                    (0, key as u32, KeyState::Released),
                    trace,
                );
            }
        }
    }
}

impl State {
    #[expect(
        clippy::many_single_char_names,
        reason = "quality backlog: rename local bindings"
    )]
    pub fn change_focus(&mut self, id: Option<u32>) {
        // A window with a modal dialog hands its keyboard to the dialog.
        let id = id.map(|id| self.modal_child(id).unwrap_or(id));
        let target = id.and_then(|id| self.surfaces.iter().find(|s| s.id == id));
        let next = target.map(|s| s.obj.clone());

        if next == self.focused {
            return;
        }

        self.foreign.changed();
        self.panel.dirty = true;
        self.xfocus.change(target.and_then(|s| s.xwindow));
        self.serial = self.serial.wrapping_add(1);

        for keyboard in &self.keyboards {
            let k = &keyboard.object;

            if let Some(old) = &self.focused
                && old.is_alive()
                && k.id().same_client_as(&old.id())
            {
                k.leave(self.serial, old)
            }

            if let Some(obj) = &next
                && k.id().same_client_as(&obj.id())
            {
                k.enter(self.serial, obj, vec![]);
                let [d, l, b, g] = self.mods;
                k.modifiers(self.serial, d, l, b, g)
            }
        }

        self.xwindows_changed = true;
        self.focused = next;
        self.input_lock_focus();
        self.ime_focus();
        self.clipboard_focus();
        self.primary_focus();
        self.trace
            .push(Event::Number("focus", id.unwrap_or(0).into()));
    }

    pub fn reset_input(&mut self) {
        if self.routes.contains(&KeyRoute::Pass) {
            for i in 0..self.pressed.len() {
                if self.routes[i] == KeyRoute::Pass {
                    self.release_pass(0, i as u32);
                }
            }
        }

        self.portal_shortcuts_release_all();
        self.pressed.fill(false);
        self.routes.fill(KeyRoute::Focus);

        // Caps Lock is a toggle, not a held key: it survives the reset.
        self.modifiers([0, 0, self.mods[2], 0]);
        self.update_tile_preview_key();
    }

    /// Recomputes the depressed modifier mask when `key` is a modifier key.
    fn update_modifiers(&mut self, key: u32) {
        let modifier = match key {
            42 | 54 => Some((SHIFT, 42, 54)),
            56 | 100 => Some((ALT, 56, 100)),
            125 | 126 => Some((SUPER, 125, 126)),
            29 | 97 => Some((4, 29, 97)),
            _ => None,
        };

        if let Some((mask, left, right)) = modifier {
            let mut mods = self.mods;
            mods[0] &= !mask;

            if self.pressed[left] || self.pressed[right] {
                mods[0] |= mask
            }

            self.modifiers(mods)
        }

        if self.keys.tile_drag_key == Some(key) {
            self.update_tile_preview_key();
        }

        if key == KEY_CAPS_LOCK && self.pressed[key as usize] {
            let mut mods = self.mods;
            mods[2] ^= LOCK_MODIFIER;
            self.modifiers(mods);
            self.show_caps_lock();
        }
    }

    pub(crate) fn set_num_lock(&mut self, enabled: bool) {
        if self.share.shortcuts.num_lock_led == Some(enabled) {
            return;
        }

        self.share.shortcuts.num_lock_led = Some(enabled);
        self.modifiers(self.mods);
    }

    pub fn key(&mut self, time: u32, key: u32, down: bool) {
        let _dispatch = stilra_trace::profile::span!(
            "key-dispatch",
            [u64::from(time), u64::from(key), u64::from(down), 0]
        );
        self.note_input();
        self.trace.push(Event::Key(key, down));
        let i = key as usize;

        if i >= self.pressed.len() {
            return;
        }

        if !self.session_lock.locked() {
            self.pass_xkey(time, key, down);
        }

        self.pressed[i] = down;
        self.update_modifiers(key);

        if self.dnd_key(key, down) {
            return;
        }

        if !down {
            match std::mem::take(&mut self.routes[i]) {
                KeyRoute::Binding => {
                    self.portal_shortcut_release(time, key);
                    return;
                }
                KeyRoute::Pass => {
                    self.release_pass(time, key);
                    return;
                }
                KeyRoute::ReloadedFocus => return self.release_reloaded_focus(time, key),
                KeyRoute::Focus => {}
            }
        }

        if down && key == 1 && self.cancel_tile_preview() {
            self.routes[i] = KeyRoute::Binding;
            return;
        }

        let combo = Combo {
            modifiers: self.mods[0],
            key,
        };

        // A shortcut inhibitor on the focused surface takes every key, global keys included.
        let shortcuts = down && !self.shortcuts_inhibited();
        let action = shortcuts
            .then(|| self.keys.action(self.binding_mod, combo))
            .flatten();
        if down
            && (self.routes[i] == KeyRoute::Pass
                || (shortcuts
                    && !self.keys.pass.is_empty()
                    && self.pass_press(time, combo, action.is_some())))
        {
            self.routes[i] = KeyRoute::Pass;
            return;
        }

        if down && key == 1 && self.dismiss_popup() {
            self.routes[i] = KeyRoute::Binding;
            return;
        }

        if let Some(action) = action {
            self.routes[i] = KeyRoute::Binding;
            self.execute(action);
            self.trace.push(Event::Action(action.name()));
            return;
        }

        // No wm action: a portal GlobalShortcuts trigger may own the combo.
        if shortcuts && self.portal_shortcut_press(time, key, combo) {
            self.routes[i] = KeyRoute::Binding;
            return;
        }

        // An input method with a keyboard grab takes the key instead of the focused client.
        if self.ime_grab_key(time, key, down) {
            return;
        }

        self.deliver_key(time, key, down);
    }

    fn deliver_key(&mut self, time: u32, key: u32, down: bool) {
        let i = key as usize;
        self.serial = self.serial.wrapping_add(1);

        let held = self.xfocus.hold(self.serial, time, key, down, self.mods);

        self.record_key_grab(key, down && !held);

        for keyboard in &mut self.keyboards {
            let k = &keyboard.object;
            let mask = 1u64 << (i % 64);
            keyboard.focused_presses[i / 64] &= !mask;

            if self
                .focused
                .as_ref()
                .is_some_and(|s| k.id().same_client_as(&s.id()))
            {
                if down {
                    keyboard.focused_presses[i / 64] |= mask;
                }

                if held {
                    continue;
                }

                k.key(
                    self.serial,
                    time,
                    key,
                    if down {
                        KeyState::Pressed
                    } else {
                        KeyState::Released
                    },
                );
                stilra_trace::profile::instant!(
                    "key-delivery",
                    [u64::from(time), u64::from(key), u64::from(self.serial), 0]
                );

                #[cfg(feature = "input-trace")]
                if down {
                    self.trace.keyboard_queued(key);
                }
            }
        }
    }
}
