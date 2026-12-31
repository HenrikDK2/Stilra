use super::{App, Role};
use files_app_input::prelude::*;
use files_app_nav::prelude::*;
use files_app_ops::prelude::*;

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
            self.input.release_grip();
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
        let app = &mut self.0;
        if app
            .details
            .update_date(app.settings.grid.active, &app.zone)
            .1
        {
            app.damage.add(app.layout.list.area());
        }
        self.queue_space();
        crate::app::ops_ui::clipboard::ClipboardImpl::refresh_clipboard(&mut self.0);
    }

    /// Damages what looks different with and without keyboard focus. Call it while the
    /// window has the focus: before losing it or after gaining it.
    fn damage_focus(&mut self) {
        if self.focus_beyond_ring() {
            let app = &mut self.0;
            app.damage.add(app.layout.path);
            app.damage.add(app.layout.list.area());
        }

        self.0.damage_focus_ring();
    }

    /// Text fields and dialogs draw the focus themselves.
    fn focus_beyond_ring(&mut self) -> bool {
        self.flash.open()
            || self.network.open()
            || self.ops.overlays_list()
            || self.main_text_edit().is_some()
    }
}
