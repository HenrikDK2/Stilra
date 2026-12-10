use super::*;
use std::{fs::File, os::fd::AsFd};
use wayland_server::protocol::wl_keyboard::KeymapFormat;

/// The US keymap in a sealed anonymous file, and its size with the trailing NUL
/// that `wl_keyboard.keymap` expects.
pub(crate) fn sealed_us_keymap() -> std::io::Result<(File, u32)> {
    use std::io::Write;

    let mut keymap = stilra_sys::memory::anonymous_file()?;
    let us = stilra_keymap::US_XKB;
    keymap.write_all(us.as_bytes())?;
    keymap.write_all(&[0])?;
    stilra_sys::memory::seal(&keymap)?;

    Ok((keymap, us.len() as u32 + 1))
}

const KEY_LEFT_ALT: usize = 56;
pub(super) const KEY_RIGHT_ALT: u32 = 100;

impl State {
    pub(crate) fn source_modifiers(&mut self, mods: [u32; 4]) {
        self.seat.source_keyboard_group = mods[3];
        self.modifiers(mods);
    }

    pub fn modifiers(&mut self, mut mods: [u32; 4]) {
        if let Some(enabled) = self.share.shortcuts.num_lock_led {
            mods[2] &= !NUM_LOCK_MODIFIER;

            if enabled {
                mods[2] |= NUM_LOCK_MODIFIER;
            }
        }

        if let Some(layouts) = &self.seat.keyboard_layouts {
            mods[3] = layouts.group();
            mods[0] = self.configured_alt(mods[0]);
        }

        if self.seat.mods == mods {
            return;
        }

        let before = self.seat.mods[0];
        self.seat.mods = mods;
        self.update_dnd_modifiers();
        self.update_tile_preview_key();
        self.send_modifiers();
        self.indicator_modifiers(mods[0]);

        if !self.session_lock.locked() {
            self.overview_modifiers(before, mods[0]);
        }
    }

    pub(super) fn configured_alt(&self, depressed: u32) -> u32 {
        let (clear_mask, right_alt) = self
            .seat
            .keyboard_layouts
            .as_ref()
            .map_or((ALT, ALT), layouts::Layouts::alt_masks);
        let left = if self.seat.pressed[KEY_LEFT_ALT] {
            ALT
        } else {
            0
        };

        let right = if self.seat.pressed[KEY_RIGHT_ALT as usize] {
            right_alt
        } else {
            0
        };

        depressed & !clear_mask | left | right
    }

    #[expect(
        clippy::many_single_char_names,
        reason = "quality backlog: rename local bindings"
    )]
    pub(super) fn send_modifiers(&mut self) {
        self.serial = self.serial.wrapping_add(1);
        let [d, l, b, g] = self.seat.mods;

        for keyboard in &self.seat.keyboards {
            let k = &keyboard.object;

            if self
                .focused
                .as_ref()
                .is_some_and(|s| k.id().same_client_as(&s.id()))
            {
                k.modifiers(self.serial, d, l, b, g)
            }
        }

        self.ime_grab_modifiers();
    }

    #[expect(
        clippy::many_single_char_names,
        reason = "quality backlog: rename local bindings"
    )]
    pub fn init_keyboard(&self, k: &WlKeyboard) {
        let (file, size) = self.active_keymap();
        k.keymap(KeymapFormat::XkbV1, file.as_fd(), size);

        if k.version() >= 4 {
            let (rate, delay) = self.seat.devices.repeat();
            k.repeat_info(rate as i32, delay as i32)
        }

        if let Some(obj) = &self.focused
            && k.id().same_client_as(&obj.id())
        {
            k.enter(self.serial, obj, vec![]);
            let [d, l, b, g] = self.seat.mods;
            k.modifiers(self.serial, d, l, b, g)
        }
    }

    pub fn set_keymap(&mut self, file: File, size: u32) {
        self.seat.keymap = file;
        self.seat.keymap_size = size;

        if self.seat.keyboard_layouts.is_none() {
            self.send_keymap();
        }
    }

    pub(crate) fn active_keymap(&self) -> (&File, u32) {
        self.seat.keyboard_layouts.as_ref().map_or(
            (&self.seat.keymap, self.seat.keymap_size),
            layouts::Layouts::keymap,
        )
    }

    pub(super) fn send_keymap(&self) {
        let (file, size) = self.active_keymap();

        for keyboard in &self.seat.keyboards {
            let k = &keyboard.object;
            k.keymap(KeymapFormat::XkbV1, file.as_fd(), size)
        }

        self.ime_grab_keymap();
    }
}
