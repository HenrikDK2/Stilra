use crate::{state::State, trace::Event};
use std::{fs::File, os::fd::AsFd};
use wayland_server::protocol::wl_surface::WlSurface;
use wayland_server::{
    Resource,
    protocol::wl_keyboard::{KeyState, KeymapFormat, WlKeyboard},
};
use wm_core::{
    action::Action,
    config::Combo,
    keymap::{ALT, SHIFT, SUPER},
};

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
        let target = id.and_then(|id| self.surfaces.iter().find(|s| s.id == id));
        let next = target.map(|s| s.obj.clone());
        if next == self.focused {
            return;
        }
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
        self.clipboard_focus();
        self.trace
            .push(Event::Number("focus", id.unwrap_or(0).into()));
    }
    pub fn set_keymap(&mut self, file: File, size: u32) {
        self.keymap = file;
        self.keymap_size = size;
        for keyboard in &self.keyboards {
            let k = &keyboard.object;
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
    }
    pub fn reset_input(&mut self) {
        if self.routes.contains(&KeyRoute::Pass) {
            for i in 0..self.pressed.len() {
                if self.routes[i] == KeyRoute::Pass {
                    self.release_pass(0, i as u32);
                }
            }
        }
        self.pressed.fill(false);
        self.routes.fill(KeyRoute::Focus);
        self.modifiers([0; 4])
    }
    fn release_pass(&mut self, time: u32, key: u32) {
        self.route_xrule(
            time,
            Combo {
                key,
                modifiers: self.mods[0],
            },
            false,
            false,
        );
        self.serial = self.serial.wrapping_add(1);
        for k in &mut self.keyboards {
            let Some(recipients) = &mut k.recipients else {
                continue;
            };
            let id = std::mem::take(&mut recipients[key as usize]);
            if id != 0 {
                k.deliver(
                    id,
                    self.focused.as_ref(),
                    self.mods,
                    self.serial,
                    (time, key, KeyState::Released),
                    &mut self.trace,
                );
            }
        }
    }
    fn pass_press(&mut self, time: u32, combo: Combo, bound: bool) -> bool {
        let Some(exclusive) = self.keys.pass_mode(combo) else {
            return false;
        };
        if bound && !exclusive {
            return false;
        }
        self.route_xrule(time, combo, true, exclusive);
        self.serial = self.serial.wrapping_add(1);
        for k in &mut self.keyboards {
            let focused = self
                .focused
                .as_ref()
                .filter(|s| k.object.id().same_client_as(&s.id()));
            let target = self.surfaces.iter().find(|s| {
                s.mapped
                    && (s.xwindow.is_none() || Some(&s.obj) == focused)
                    && s.pass_combos.binary_search(&combo).is_ok()
                    && k.object.id().same_client_as(&s.obj.id())
            });
            let id = target.map(|s| s.id).or_else(|| {
                if exclusive {
                    return None;
                }
                let f = focused?;
                self.surfaces.iter().find(|s| s.obj == *f).map(|s| s.id)
            });
            if let Some(id) = id {
                if focused.is_some() {
                    self.grab_serial = Some(self.serial)
                }
                k.recipients.as_mut().unwrap()[combo.key as usize] = id;
                k.deliver(
                    id,
                    self.focused.as_ref(),
                    self.mods,
                    self.serial,
                    (time, combo.key, KeyState::Pressed),
                    &mut self.trace,
                );
            }
        }
        true
    }
    pub fn key(&mut self, time: u32, key: u32, down: bool) {
        self.trace.push(Event::Key(key, down));
        let i = key as usize;
        if i >= self.pressed.len() {
            return;
        }
        self.pass_xkey(time, key, down);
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
        if !down {
            match std::mem::take(&mut self.routes[i]) {
                KeyRoute::Binding => return,
                KeyRoute::Pass => {
                    self.release_pass(time, key);
                    return;
                }
                KeyRoute::ReloadedFocus => return self.release_reloaded_focus(time, key),
                KeyRoute::Focus => {}
            }
        }
        let combo = Combo {
            modifiers: self.mods[0],
            key,
        };
        let action = down
            .then(|| self.keys.action(self.binding_mod, combo))
            .flatten();
        if down
            && (self.routes[i] == KeyRoute::Pass
                || (!self.keys.pass.is_empty() && self.pass_press(time, combo, action.is_some())))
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
            match action {
                Action::Terminal | Action::Launcher => {
                    self.launch_program(action == Action::Terminal);
                }
                Action::Exit => self.exit = true,
                Action::Close => {
                    if let Some(s) = self
                        .surfaces
                        .iter()
                        .find(|s| Some(&s.obj) == self.focused.as_ref())
                    {
                        if let Some(id) = s.xwindow {
                            self.xclose = Some(id);
                        } else if let Some(layer) = &s.layer {
                            layer.closed()
                        } else if let Some(top) = &s.top {
                            top.close()
                        }
                    }
                }
                Action::Focus(d) | Action::Swap(d) => {
                    self.model.navigate(d, matches!(action, Action::Swap(_)));
                    if let Some(id) = self.model.current()
                        && self.model.floating(id)
                        && let Some(r) = self.model.rect(id)
                    {
                        self.dirty.add(r);
                    }
                    self.arrange()
                }
                Action::CycleLayout { forward } => {
                    self.model.cycle_layout(forward);
                    self.arrange()
                }
                Action::Float => {
                    if let Some(id) = self.model.current() {
                        self.set_floating(id, !self.model.floating(id), None);
                    }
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
        let held = self.xfocus.hold(self.serial, time, key, down, self.mods);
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
                )
            }
        }
    }
}
