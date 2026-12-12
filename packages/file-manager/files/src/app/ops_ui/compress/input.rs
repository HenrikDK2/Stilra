use crate::app::bindings;
use files_ops::compress::ArchiveFormat;
use stilra_app::wl::KeyEvent;

use super::{App, Focus, paint};

impl App {
    pub(in super::super) fn compress_key(&mut self, event: KeyEvent) -> bool {
        let Some(edit) = self.ops.compress.as_mut() else {
            return false;
        };

        edit.keyboard = true;
        let typing = edit.focus == Focus::Name;

        let format = edit.focus == Focus::Format;
        let button = matches!(edit.focus, Focus::Cancel | Focus::Create);

        match event.sym {
            bindings::ESC if edit.menu => edit.menu = false,
            bindings::ESC => self.ops.compress = None,
            bindings::ENTER if edit.menu => edit.menu = false,
            bindings::ENTER | 0x20 if edit.focus == Focus::Cancel => self.ops.compress = None,
            bindings::ENTER | 0x20 if edit.focus == Focus::Encrypt => edit.toggle(),
            bindings::ENTER if edit.focus == Focus::Password => edit.focus = Focus::Confirm,
            bindings::ENTER => self.create_archive(),
            0x20 if edit.focus == Focus::Create => self.create_archive(),
            bindings::TAB => edit.tab(event.mods.shift()),
            0xfe20 => edit.tab(true),
            _ if button => {}
            0x20 if format => edit.menu = !edit.menu,
            bindings::DOWN | bindings::UP if format && !edit.menu => edit.menu = true,
            bindings::LEFT | bindings::UP if format => edit.step(-1),
            bindings::RIGHT | bindings::DOWN if format => edit.step(1),
            _ if !typing => {
                if let Some(field) = edit.credential() {
                    stilra_app::text_field::key(field, event);
                }
            }
            _ => {
                stilra_app::text_field::key(&mut edit.name, event);
                edit.refresh();
            }
        }

        if let Some(edit) = self.ops.compress.as_mut() {
            edit.sync_rings();
        }

        self.trace_menu();
        self.operation_damage();

        true
    }

    /// Report the open list's and the trigger's x/width for the journey.
    fn trace_menu(&self) {
        let Some(edit) = self.ops.compress.as_ref().filter(|edit| edit.menu) else {
            return;
        };

        let geometry = paint::Geometry::new(self.layout, edit);
        let (menu, trigger) = (geometry.menu_area(), geometry.suffix);
        self.trace.emit(format_args!(
            "files-compress-menu x={} width={} trigger-x={} trigger-width={}",
            menu.x, menu.width, trigger.x, trigger.width
        ));
    }

    pub(in super::super) fn compress_click(&mut self, x: i32, y: i32) -> bool {
        let Some(edit) = self.ops.compress.as_mut() else {
            return false;
        };

        edit.keyboard = false;
        let geometry = paint::Geometry::new(self.layout, edit);

        if edit.menu {
            // An open list takes the click: pick a format, or just close.
            let hit = geometry.format_hit(x, y);
            edit.menu = false;

            if let Some(index) = hit {
                edit.pick_format(ArchiveFormat::ALL[index]);
            }
        } else if geometry.actions[0].contains(x, y) {
            self.ops.compress = None;
        } else if geometry.actions[1].contains(x, y) {
            self.create_archive();
        } else if geometry.encrypt.contains(x, y) {
            edit.toggle();
        } else if edit.passwords.is_some() && geometry.password.contains(x, y) {
            edit.focus = Focus::Password;
        } else if edit.passwords.is_some() && geometry.confirm.contains(x, y) {
            edit.focus = Focus::Confirm;
        } else if edit.passwords.is_none() && geometry.suffix.contains(x, y) {
            edit.focus = Focus::Format;
            edit.menu = true;
        } else if geometry.name.contains(x, y) {
            edit.focus = Focus::Name;
        }

        if let Some(edit) = self.ops.compress.as_mut() {
            edit.sync_rings();
        }

        self.trace_menu();
        self.operation_damage();

        true
    }
}
