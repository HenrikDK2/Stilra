use super::{App, Role};

impl App {
    pub(super) fn leave_keyboard(&mut self, role: Role) {
        if let Role::Properties(id) = role {
            self.blur_properties(id);
            return;
        }

        if let Some(menu) = &mut self.menu
            && menu.keyboard_focus == Some(role)
        {
            menu.keyboard_focus = None;

            if let Some(edit) = menu.open_with.active_edit() {
                edit.stop_caret();
                menu.damage.add(menu.area);
            }
        }

        if role == Role::Main {
            self.stop_dialog_move();
            self.cancel_marquee();
            self.network.blur();
            self.input.keyboard_active = false;
            self.damage.add(self.layout.list.area());

            if self.network.open() {
                self.invalidate();
            }

            self.input.sidebar_action = false;

            if self.input.sidebar_focused {
                self.damage.add(self.layout.sidebar);
            }

            if self.menu.is_none()
                && let Some((target, edit)) = self.focused_text_edit()
            {
                edit.stop_caret();
                self.text_edit_changed(target);
            }

            self.blur_operation_sheet();
        }
    }
}
