use super::{CompressEdit, Ease, Focus, geometry::Geometry};
use crate::layout::Layout;
use files_core::Entries;
use files_ops::compress::ArchiveFormat;
use stilra_app::{keymap as bindings, ui::widgets::Decision, wl::KeyEvent};

impl CompressEdit {
    pub fn sync_rings(&mut self, animate: bool) {
        let now = stilra_sys::time::monotonic_ns();
        let set = |ease: &mut Ease, on| {
            if animate {
                ease.set(on, now);
            } else {
                *ease = Ease::resting(on);
            }
        };
        set(&mut self.open, self.menu);
        set(&mut self.checked, self.passwords.is_some());
        for (index, ease) in self.ring.iter_mut().enumerate() {
            set(ease, self.keyboard && self.focus as usize == index);
        }
    }

    pub fn key(&mut self, event: KeyEvent, entries: &Entries) -> Option<Decision> {
        self.keyboard = true;
        let typing = self.focus == Focus::Name;
        let format = self.focus == Focus::Format;
        let button = matches!(self.focus, Focus::Cancel | Focus::Create);

        match event.sym {
            bindings::ESC if self.menu => self.menu = false,
            bindings::ESC => return Some(Decision::Cancel),
            bindings::ENTER if self.menu => self.menu = false,
            bindings::ENTER | 0x20 if self.focus == Focus::Cancel => return Some(Decision::Cancel),
            bindings::ENTER | 0x20 if self.focus == Focus::Encrypt => self.toggle(),
            bindings::ENTER if self.focus == Focus::Password => self.focus = Focus::Confirm,
            bindings::ENTER => return self.valid().then_some(Decision::Accept),
            0x20 if self.focus == Focus::Create => return self.valid().then_some(Decision::Accept),
            bindings::TAB | bindings::ISO_LEFT_TAB => self.tab(event.mods.reverse_tab(event.sym)),
            _ if button => {}
            0x20 if format => self.menu = !self.menu,
            bindings::DOWN | bindings::UP if format && !self.menu => self.menu = true,
            bindings::LEFT | bindings::UP if format => self.step(-1, entries),
            bindings::RIGHT | bindings::DOWN if format => self.step(1, entries),
            _ if !typing => {
                if let Some(field) = self.credential() {
                    stilra_app::text_field::key(field, event);
                }
            }
            _ => {
                stilra_app::text_field::key(&mut self.name, event);
                self.refresh(entries);
            }
        }

        None
    }

    pub fn click(&mut self, layout: Layout, x: i32, y: i32, entries: &Entries) -> Option<Decision> {
        self.keyboard = false;
        let geometry = Geometry::new(layout, self);

        if self.menu {
            // An open list takes the click: pick a format, or just close.
            let hit = geometry.format_hit(x, y);
            self.menu = false;

            if let Some(index) = hit {
                self.pick_format(ArchiveFormat::ALL[index], entries);
            }
        } else if geometry.actions[0].contains(x, y) {
            return Some(Decision::Cancel);
        } else if geometry.actions[1].contains(x, y) {
            return self.valid().then_some(Decision::Accept);
        } else if geometry.encrypt.contains(x, y) {
            self.toggle();
        } else if self.passwords.is_some() && geometry.password.contains(x, y) {
            self.focus = Focus::Password;
        } else if self.passwords.is_some() && geometry.confirm.contains(x, y) {
            self.focus = Focus::Confirm;
        } else if self.passwords.is_none() && geometry.suffix.contains(x, y) {
            self.focus = Focus::Format;
            self.menu = true;
        } else if geometry.name.contains(x, y) {
            self.focus = Focus::Name;
        }

        None
    }
}
