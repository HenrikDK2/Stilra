use super::*;
use std::{fs::File, os::fd::AsFd};
use wayland_server::protocol::wl_keyboard::KeymapFormat;
impl State {
    #[expect(
        clippy::many_single_char_names,
        reason = "quality backlog: rename local bindings"
    )]
    pub fn modifiers(&mut self, mods: [u32; 4]) {
        if self.mods == mods {
            return;
        }

        self.mods = mods;
        self.serial = self.serial.wrapping_add(1);
        let [d, l, b, g] = mods;

        for keyboard in &self.keyboards {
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
        k.keymap(KeymapFormat::XkbV1, self.keymap.as_fd(), self.keymap_size);

        if k.version() >= 4 {
            let (rate, delay) = self.devices.repeat();
            k.repeat_info(rate as i32, delay as i32)
        }

        if let Some(obj) = &self.focused
            && k.id().same_client_as(&obj.id())
        {
            k.enter(self.serial, obj, vec![]);
            let [d, l, b, g] = self.mods;
            k.modifiers(self.serial, d, l, b, g)
        }
    }

    pub fn set_keymap(&mut self, file: File, size: u32) {
        self.keymap = file;
        self.keymap_size = size;

        for keyboard in &self.keyboards {
            let k = &keyboard.object;
            k.keymap(KeymapFormat::XkbV1, self.keymap.as_fd(), size)
        }
    }
}
