use super::{Command, Effect, Field, Hit, Page, Snapshot, View, monotonic_ns};
use panel_system::zerotier::valid_id;
use stilra_app::text_field::ClipboardCommand;
use stilra_input::keys::{
    KEY_DOWN, KEY_ENTER, KEY_ESC, KEY_KEYPAD_ENTER, KEY_SPACE, KEY_TAB, KEY_UP,
};
use stilra_wlclient::{BUTTON_LEFT, BUTTON_RIGHT, KeyEvent, PointerEvent};

impl View {
    pub(crate) fn pointer(
        &mut self,
        at: (f64, f64),
        event: PointerEvent,
        data: &Snapshot,
    ) -> Option<Effect> {
        let spot = (at.0.floor() as i32, at.1.floor() as i32);
        self.pointer = Some(spot);
        if self.menu.is_some() {
            match event {
                PointerEvent::Move { .. } => return self.menu_pointer(spot, None, data),
                PointerEvent::Button {
                    button: BUTTON_LEFT,
                    pressed,
                    ..
                } => return self.menu_pointer(spot, Some(pressed), data),
                PointerEvent::Button {
                    button: BUTTON_RIGHT,
                    pressed: true,
                    ..
                } => self.menu = None,
                _ => return None,
            }
        }
        match event {
            PointerEvent::Button {
                button: BUTTON_RIGHT,
                pressed: true,
                ..
            } => {
                let away = self.hovered() != Some(&Hit::Field);
                let command = away.then(|| self.leave_field(true)).flatten();
                if let Some(id) = self.member_at(spot.0, spot.1) {
                    self.open_menu(id, spot, data);
                }
                return command;
            }
            PointerEvent::Leave => {
                self.pointer = None;
                self.pressed = None;
            }
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed,
                ..
            } => {
                let hit = self.hovered().cloned();
                if pressed {
                    let saved = (hit != Some(Hit::Field))
                        .then(|| self.leave_field(true))
                        .flatten();
                    if saved.is_some() {
                        self.pressed = hit;
                        return saved;
                    }
                    self.driver.grab(monotonic_ns());
                    self.pressed = hit.clone();
                    self.focus = hit.filter(|h| *h == Hit::Field);
                    self.feedback = Default::default();
                } else if let Some(original) = self.pressed.take()
                    && Some(&original) == hit.as_ref()
                {
                    return self.activate(original, data);
                }
            }
            PointerEvent::Scroll { .. } => {
                self.pressed = None;
                if !matches!(self.focus, Some(Hit::Field | Hit::Back | Hit::Switch(_))) {
                    self.focus = None;
                    self.feedback = Default::default();
                }

                let animate = self.animate();
                self.driver
                    .input(&mut self.offset, self.max, animate, event);
            }
            _ => {}
        }
        None
    }

    pub(crate) fn key(&mut self, event: KeyEvent, data: &Snapshot) -> Option<Effect> {
        let hovered = self.hovered().cloned();
        self.pointer = None;
        self.pressed = None;
        if self.menu.is_some() {
            return self.menu_key(event.key, data);
        }
        if self.rename.is_some() {
            return self.rename_key(event);
        }
        if !event.repeated && self.row_key(event.key, event.mods.shift(), hovered, data) {
            return None;
        }
        if !event.repeated
            && ClipboardCommand::for_key(event.sym, event.mods) == Some(ClipboardCommand::Copy)
            && let Some(hit @ Hit::Copy(..)) = self.focus.clone()
        {
            return self.activate(hit, data);
        }
        let editing = self.focus == Some(Hit::Field);
        match event.key {
            KEY_ESC if !event.repeated => return self.activate(Hit::Back, data),
            KEY_TAB | KEY_UP | KEY_DOWN => self.step(
                event.key == KEY_UP || event.key == KEY_TAB && event.mods.shift(),
                data,
            ),
            KEY_ENTER | KEY_KEYPAD_ENTER if editing && !event.repeated => return self.submit(),
            KEY_ENTER | KEY_KEYPAD_ENTER | KEY_SPACE if !editing && !event.repeated => {
                if let Some(hit) = self.focus.clone() {
                    return self.activate(hit, data);
                }
                self.step(false, data);
            }
            _ if editing => {
                stilra_app::text_field::key(&mut self.field, event);
            }
            _ => {}
        }
        None
    }

    fn rename_key(&mut self, event: KeyEvent) -> Option<Effect> {
        match event.key {
            KEY_ESC if !event.repeated => self.leave_field(false),
            KEY_TAB | KEY_ENTER | KEY_KEYPAD_ENTER if !event.repeated => self.leave_field(true),
            KEY_TAB | KEY_ENTER | KEY_KEYPAD_ENTER | KEY_UP | KEY_DOWN => None,
            _ => {
                stilra_app::text_field::key(&mut self.field, event);
                None
            }
        }
    }

    fn step(&mut self, reverse: bool, data: &Snapshot) {
        let len = self.targets.len();
        if len == 0 {
            // A second key can arrive before the first expanded frame. Never
            // use stale pointer targets to resolve the newly available ID.
            if !reverse
                && self.focus == Some(Hit::Ids)
                && self.ids.open()
                && let Some((network, None)) = self.page.details(data)
            {
                self.ids.settle();
                self.focus = Some(Hit::Copy(3, network.id.clone()));
            }
            return;
        }
        let index = self
            .targets
            .iter()
            .position(|(_, h)| self.focus.as_ref() == Some(h));
        let next = if reverse {
            (index.unwrap_or(0) + len - 1) % len
        } else {
            index.map_or(0, |i| (i + 1) % len)
        };
        // Keyboard traversal must use the settled rows, even on a short output.
        if self.ids.moving() && matches!(self.targets[next].1, Hit::Copy(3.., _) | Hit::Open(_)) {
            let before = self.hidden_ids();
            self.ids.settle();
            let shift = before - self.hidden_ids();
            self.max = (self.max + shift).max(0);
            for (rect, hit) in &mut self.targets {
                if matches!(hit, Hit::Open(_) | Hit::Copy(6.., _)) {
                    rect.y += shift;
                }
            }
        }
        let (rect, hit) = &self.targets[next];
        self.focus = Some(hit.clone());
        self.feedback = Default::default();
        if matches!(hit, Hit::Switch(_) | Hit::Back) {
            return;
        }
        let top = rect.y - self.viewport.y + self.offset;
        let min = top + rect.height - self.viewport.height;
        let animate = self.animate();
        self.driver.reveal(
            &mut self.offset,
            self.max,
            animate,
            monotonic_ns(),
            |goal| goal.max(min).min(top),
        );
    }

    fn submit(&mut self) -> Option<Effect> {
        let id = self.field.value().trim();
        if !valid_id(id) {
            self.invalid = true;
            self.focus = Some(Hit::Field);
            return None;
        }
        let command = Command::Join(id.to_owned());
        Some(Effect::Command(command))
    }

    fn activate(&mut self, hit: Hit, data: &Snapshot) -> Option<Effect> {
        if !self.page.available(data) {
            self.navigate(Page::List);
            return None;
        }
        match hit {
            Hit::Switch(on) if on == data.health.running() => {
                return Some(Effect::Command(if on {
                    Command::Stop
                } else {
                    Command::Start
                }));
            }
            Hit::Open(page) if page.available(data) => self.navigate(page),
            Hit::Ids => {
                static DURATION: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
                let duration = if self.animate() {
                    *DURATION.get_or_init(|| {
                        stilra_app::motion::MotionPreference::session()
                            .duration_ns(super::DisclosureMotion::DURATION_MS)
                    })
                } else {
                    0
                };
                self.ids.toggle(monotonic_ns(), duration);
                self.targets.clear();
                self.feedback = Default::default();
            }
            Hit::Retry => return Some(Effect::Command(Command::Refresh)),
            Hit::Back if self.page == Page::List => return Some(Effect::Close),
            Hit::Back | Hit::Cancel => {
                if hit == Hit::Cancel {
                    self.field = Field::default();
                }
                self.back(data);
            }
            Hit::Submit => return self.submit(),
            Hit::Copy(_, ref value) => {
                self.focus = Some(hit.clone());
                return Some(Effect::Copy(value.clone()));
            }
            _ => {}
        }
        None
    }
}
