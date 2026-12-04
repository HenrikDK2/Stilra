use super::*;
use std::{fs::File, os::fd::AsFd};
use wayland_server::protocol::wl_keyboard::KeymapFormat;
impl State {
    pub fn init_keyboard(&self, k: &WlKeyboard) {
        k.keymap(KeymapFormat::XkbV1, self.keymap.as_fd(), self.keymap_size);
        if k.version() >= 4 {
            k.repeat_info(25, 600)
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
