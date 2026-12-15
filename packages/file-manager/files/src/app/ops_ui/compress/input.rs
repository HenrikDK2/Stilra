use super::{App, CompressEdit, Ease, Focus, geometry::Geometry};
use crate::app::{bindings, layout::Layout, theme::Animations};
use files_ops::compress::ArchiveFormat;
use stilra_app::{
    ui::widgets::Decision,
    wl::{BUTTON_LEFT, KeyEvent, PointerEvent},
};

impl CompressEdit {
    pub(super) fn sync_rings(&mut self, animate: bool) {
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

    pub(super) fn key(&mut self, event: KeyEvent) -> Option<Decision> {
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
            bindings::LEFT | bindings::UP if format => self.step(-1),
            bindings::RIGHT | bindings::DOWN if format => self.step(1),
            _ if !typing => {
                if let Some(field) = self.credential() {
                    stilra_app::text_field::key(field, event);
                }
            }
            _ => {
                stilra_app::text_field::key(&mut self.name, event);
                self.refresh();
            }
        }

        None
    }

    pub(super) fn click(&mut self, layout: Layout, x: i32, y: i32) -> Option<Decision> {
        self.keyboard = false;
        let geometry = Geometry::new(layout, self);

        if self.menu {
            // An open list takes the click: pick a format, or just close.
            let hit = geometry.format_hit(x, y);
            self.menu = false;

            if let Some(index) = hit {
                self.pick_format(ArchiveFormat::ALL[index]);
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

impl App {
    pub(in super::super) fn compress_key(&mut self, event: KeyEvent) -> bool {
        let Some(edit) = self.ops.compress.as_mut() else {
            return false;
        };
        let decision = edit.key(event);
        self.compress_update(decision);
        true
    }

    /// Keep wheel and secondary buttons away from the list behind the dialog.
    pub(in crate::app) fn compress_pointer(&mut self, event: PointerEvent) -> bool {
        if !self.ops.compress_overlay() {
            return false;
        }
        if !self.text_pointer(event)
            && let PointerEvent::Button {
                pressed: true,
                button: BUTTON_LEFT,
                x,
                y,
            } = event
        {
            self.compress_click(x as i32, y as i32);
        }
        true
    }

    pub(in super::super) fn compress_click(&mut self, x: i32, y: i32) -> bool {
        let Some(edit) = self.ops.compress.as_mut() else {
            return false;
        };
        let decision = edit.click(self.layout, x, y);
        self.compress_update(decision);
        true
    }

    fn compress_update(&mut self, decision: Option<Decision>) {
        match decision {
            Some(Decision::Accept) => self.create_archive(),
            Some(Decision::Cancel) => self.ops.compress = None,
            None => {}
        }
        if let Some(edit) = self.ops.compress.as_mut() {
            edit.sync_rings(self.settings.animations == Animations::On);
        }
        self.trace_menu();
        self.damage.add(self.layout.compress_area());
    }

    /// Report the open list's and the trigger's x/width for the journey.
    fn trace_menu(&self) {
        let Some(edit) = self.ops.compress.as_ref().filter(|edit| edit.menu) else {
            return;
        };

        let geometry = Geometry::new(self.layout, edit);
        let (menu, trigger) = (geometry.menu_area(), geometry.suffix);
        self.trace.emit(format_args!(
            "files-compress-menu x={} width={} trigger-x={} trigger-width={}",
            menu.x, menu.width, trigger.x, trigger.width
        ));
    }
}
