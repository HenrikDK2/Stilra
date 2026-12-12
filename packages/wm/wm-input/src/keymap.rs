//! Keymaps and modifier state of the seat, and sending them to keyboards.

use std::{fs::File, os::fd::AsFd};

use wayland_server::{
    Resource,
    protocol::{
        wl_keyboard::{KeymapFormat, WlKeyboard},
        wl_surface::WlSurface,
    },
};

use wm_core::keymap::{ALT, SHIFT, SUPER};

use crate::{
    KEY_CAPS_LOCK, LOCK_MODIFIER, NUM_LOCK_MODIFIER, Seat, keyboard::send_modifiers,
    layouts::Layouts,
};

/// The US keymap in a sealed anonymous file, and its size with the trailing NUL
/// that `wl_keyboard.keymap` expects.
pub fn sealed_us_keymap() -> std::io::Result<(File, u32)> {
    use std::io::Write;

    let mut keymap = stilra_sys::memory::anonymous_file()?;
    let us = stilra_keymap::US_XKB;
    keymap.write_all(us.as_bytes())?;
    keymap.write_all(&[0])?;
    stilra_sys::memory::seal(&keymap)?;

    Ok((keymap, us.len() as u32 + 1))
}

const KEY_LEFT_ALT: usize = 56;
pub(crate) const KEY_RIGHT_ALT: u32 = 100;

impl<H> Seat<H> {
    /// `mods` as the seat would publish them: Num Lock LED and layout group applied.
    pub fn effective_mods(&self, mut mods: [u32; 4], num_lock_led: Option<bool>) -> [u32; 4] {
        if let Some(enabled) = num_lock_led {
            mods[2] &= !NUM_LOCK_MODIFIER;

            if enabled {
                mods[2] |= NUM_LOCK_MODIFIER;
            }
        }

        if let Some(layouts) = &self.keyboard_layouts {
            mods[3] = layouts.group();
            mods[0] = self.configured_alt(mods[0]);
        }

        mods
    }

    pub fn configured_alt(&self, depressed: u32) -> u32 {
        let (clear_mask, right_alt) = self
            .keyboard_layouts
            .as_ref()
            .map_or((ALT, ALT), Layouts::alt_masks);
        let left = if self.pressed[KEY_LEFT_ALT] { ALT } else { 0 };

        let right = if self.pressed[KEY_RIGHT_ALT as usize] {
            right_alt
        } else {
            0
        };

        depressed & !clear_mask | left | right
    }

    /// New modifiers after `key` changed, when `key` is a modifier key.
    pub fn held_modifiers(&self, key: u32) -> Option<[u32; 4]> {
        self.modifier_change(key, self.mods)
    }

    /// Rebuild the depressed masks from currently held keys when removing
    /// a virtual modifier override. Keep the saved locks and group.
    pub fn restore_modifiers(&self, mut mods: [u32; 4]) -> [u32; 4] {
        for key in [42, 56, 125, 29] {
            if let Some(updated) = self.modifier_change(key, mods) {
                mods = updated;
            }
        }
        mods
    }

    fn modifier_change(&self, key: u32, mut mods: [u32; 4]) -> Option<[u32; 4]> {
        let (mask, left, right) = match key {
            42 | 54 => (SHIFT, 42, 54),
            56 | 100 => (ALT, 56, 100),
            125 | 126 => (SUPER, 125, 126),
            29 | 97 => (4, 29, 97),
            _ => return None,
        };

        mods[0] &= !mask;

        if self.pressed[left] || self.pressed[right] {
            mods[0] |= mask
        }

        Some(mods)
    }

    /// New modifiers when `key` is a Caps Lock press: it toggles Lock.
    pub fn caps_toggled(&self, key: u32) -> Option<[u32; 4]> {
        (key == KEY_CAPS_LOCK && self.pressed[key as usize]).then(|| {
            let mut mods = self.mods;
            mods[2] ^= LOCK_MODIFIER;
            mods
        })
    }

    /// Modifiers seeded once from the backend's Caps Lock LED.
    pub fn seed_caps_lock(&mut self, read_led: impl FnOnce() -> Option<bool>) -> Option<[u32; 4]> {
        if std::mem::replace(&mut self.caps_initialized, true) {
            return None;
        }

        let enabled = read_led()?;
        let mut mods = self.mods;
        mods[2] = (mods[2] & !LOCK_MODIFIER) | (u32::from(enabled) * LOCK_MODIFIER);

        Some(mods)
    }

    pub fn active_keymap(&self) -> (&File, u32) {
        self.keyboard_layouts
            .as_ref()
            .map_or((&self.keymap, self.keymap_size), Layouts::keymap)
    }

    /// Sends the active keymap to every keyboard.
    pub fn send_keymap(&self) {
        let (file, size) = self.active_keymap();

        for keyboard in &self.keyboards {
            keyboard
                .object
                .keymap(KeymapFormat::XkbV1, file.as_fd(), size)
        }
    }

    /// Sends the modifiers to keyboards of the focused client.
    pub fn send_modifiers(&self, serial: u32, focused: Option<&WlSurface>) {
        for keyboard in &self.keyboards {
            if focused.is_some_and(|s| keyboard.serves(s)) {
                send_modifiers(&keyboard.object, serial, self.mods)
            }
        }
    }

    /// Keymap, repeat and focus for a newly bound keyboard.
    pub fn init_keyboard(&self, keyboard: &WlKeyboard, serial: u32, focused: Option<&WlSurface>) {
        let (file, size) = self.active_keymap();
        keyboard.keymap(KeymapFormat::XkbV1, file.as_fd(), size);

        if keyboard.version() >= 4 {
            let (rate, delay) = self.devices.repeat();
            keyboard.repeat_info(rate as i32, delay as i32)
        }

        if let Some(obj) = focused
            && keyboard.id().same_client_as(&obj.id())
        {
            keyboard.enter(serial, obj, vec![]);
            send_modifiers(keyboard, serial, self.mods)
        }
    }
}
