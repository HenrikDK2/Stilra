use crate::{state::State, trace::Event};
use std::{fs::File, os::fd::AsFd};
use wayland_server::{
    Resource,
    protocol::wl_keyboard::{KeyState, KeymapFormat, WlKeyboard},
};
use wm_core::{
    action::Action,
    keymap::{self, ALT, SHIFT, SUPER},
};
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
    pub fn change_focus(&mut self, id: Option<u32>) {
        let next = id
            .and_then(|id| self.surfaces.iter().find(|s| s.id == id))
            .map(|s| s.obj.clone());
        if next == self.focused {
            return;
        }
        self.serial = self.serial.wrapping_add(1);
        for k in &self.keyboards {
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
        self.focused = next;
        self.clipboard_focus();
        self.trace
            .push(Event::Number("focus", id.unwrap_or(0).into()));
    }
    pub fn set_keymap(&mut self, file: File, size: u32) {
        self.keymap = file;
        self.keymap_size = size;
        for k in &self.keyboards {
            k.keymap(KeymapFormat::XkbV1, self.keymap.as_fd(), size)
        }
    }
    pub fn modifiers(&mut self, mods: [u32; 4]) {
        if self.mods == mods {
            return;
        }
        self.mods = mods;
        self.serial = self.serial.wrapping_add(1);
        let [d, l, b, g] = mods;
        for k in &self.keyboards {
            if self
                .focused
                .as_ref()
                .is_some_and(|s| k.id().same_client_as(&s.id()))
            {
                k.modifiers(self.serial, d, l, b, g)
            }
        }
    }
    pub fn reset_input(&mut self) {
        self.pressed.fill(false);
        self.consumed.fill(false);
        self.modifiers([0; 4])
    }
    pub fn key(&mut self, time: u32, key: u32, down: bool) {
        self.trace.push(Event::Key(key, down));
        let i = key as usize;
        if i >= self.pressed.len() {
            return;
        }
        self.pressed[i] = down;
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
        if !down && std::mem::take(&mut self.consumed[i]) {
            return;
        }
        if down && key == 1 && self.dismiss_popup() {
            self.consumed[i] = true;
            return;
        }
        if down && let Some(action) = keymap::lookup(self.binding_mod, self.mods[0], key) {
            self.consumed[i] = true;
            match action {
                Action::Terminal | Action::Launcher => {
                    if let Some(pid) = self.programs.launch(action == Action::Terminal) {
                        self.trace.push(Event::Number("spawn", pid.into()))
                    }
                }
                Action::Exit => self.exit = true,
                Action::Close => {
                    if let Some(s) = self
                        .surfaces
                        .iter()
                        .find(|s| Some(&s.obj) == self.focused.as_ref())
                    {
                        if let Some(layer) = &s.layer {
                            layer.closed()
                        } else if let Some(top) = &s.top {
                            top.close()
                        }
                    }
                }
                Action::Focus(d) | Action::Swap(d) => {
                    self.model.navigate(d, matches!(action, Action::Swap(_)));
                    self.arrange()
                }
                Action::CycleLayout { forward } => {
                    self.model.cycle_layout(forward);
                    self.arrange()
                }
                Action::Fullscreen => {
                    self.model.toggle();
                    self.arrange()
                }
                Action::Workspace(i) => {
                    self.model.switch(i);
                    self.arrange()
                }
                Action::Send(i) => {
                    self.model.send(i);
                    self.arrange()
                }
            }
            self.trace.push(Event::Action(action.name()));
            return;
        }
        self.serial = self.serial.wrapping_add(1);
        if down {
            self.grab_serial = Some(self.serial)
        }
        for k in &self.keyboards {
            if self
                .focused
                .as_ref()
                .is_some_and(|s| k.id().same_client_as(&s.id()))
            {
                k.key(
                    self.serial,
                    time,
                    key,
                    if down {
                        KeyState::Pressed
                    } else {
                        KeyState::Released
                    },
                )
            }
        }
    }
}
