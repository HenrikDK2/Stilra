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
            self.input.sidebar_drag = None;
            self.cancel_menu_probe();
            self.stop_dialog_move();
            self.cancel_marquee();
            self.network.blur();
            self.damage_focus();
            self.input.keyboard_active = false;

            if self.network.open() {
                self.invalidate();
            }

            self.input.sidebar_action = false;

            if self.menu.is_none()
                && let Some((target, edit)) = self.focused_text_edit()
            {
                edit.stop_caret();
                self.text_edit_changed(target);
            }

            self.blur_operation_sheet();
        }
    }

    pub(super) fn enter_keyboard(&mut self) {
        if std::mem::replace(&mut self.input.keyboard_active, true) {
            return;
        }

        self.trace.emit(format_args!("files-keyboard-main"));
        self.damage_focus();
        // Only a repaint refreshes relative dates, and this window may have
        // been left alone since yesterday.
        self.update_list_date();
        self.queue_space();
        self.refresh_clipboard();
    }

    /// Damages what looks different with and without keyboard focus. Call it while the
    /// window has the focus: before losing it or after gaining it.
    fn damage_focus(&mut self) {
        if self.focus_beyond_ring() {
            self.damage.add(self.layout.path);
            self.damage.add(self.layout.list.area());
        }

        self.damage_focus_ring();
    }

    /// Text fields and dialogs draw the focus themselves.
    fn focus_beyond_ring(&mut self) -> bool {
        self.flash.open()
            || self.network.open()
            || self.ops.overlays_list()
            || self.main_text_edit().is_some()
    }

    /// Damages the one row, tile or sidebar entry that shows the keyboard focus, if any.
    pub(in crate::app) fn damage_focus_ring(&mut self) {
        if !self.input.keyboard_navigation() {
            return;
        }

        if self.input.sidebar_focused {
            self.damage.add(self.layout.sidebar);
        } else if let Some(index) = self.list_focus() {
            self.damage_item(index);
        }
    }
}
