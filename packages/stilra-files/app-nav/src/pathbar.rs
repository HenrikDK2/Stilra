pub mod query;

pub use files_app_state::pathbar::{EditTarget, PathBar, active_edit};

use files_app_state::{App, Host};
use stilra_app::{
    ui::TextEdit,
    wl::{BUTTON_LEFT, PointerEvent},
};
use stilra_sys::time::monotonic_ns;

use super::navigation::Direction;

pub trait PathBarImpl {
    fn path_pointer(&mut self, event: PointerEvent) -> bool;
    fn focused_text_edit(&mut self) -> Option<(EditTarget, &mut TextEdit)>;
    fn main_text_edit(&mut self) -> Option<(EditTarget, &mut TextEdit)>;
    fn text_pointer(&mut self, event: PointerEvent) -> bool;
    fn text_edit_changed(&mut self, target: EditTarget);
    fn text_caret_deadline(&mut self, now: u64) -> Option<u64>;
}

impl<D: Host> PathBarImpl for App<D> {
    fn path_pointer(&mut self, event: PointerEvent) -> bool {
        let crumbs = &mut self.pathbar.crumbs;
        let now = monotonic_ns();

        if self.pathbar.edit.is_some()
            || self.filter.query.is_some()
            || self.menu.is_some()
            || self.flash.open()
            || self.ops.overlays_list()
        {
            if crumbs.hover(None, now) || crumbs.moving(now) {
                self.damage.add(self.layout.path);
            }

            crumbs.clear_pointer();
            return false;
        }

        match event {
            PointerEvent::Enter { x, y } | PointerEvent::Move { x, y } => {
                let at = Some((x as i32, y as i32));

                if crumbs.hover(at, now) {
                    self.damage.add(self.layout.path);
                }
            }
            PointerEvent::Leave => {
                if crumbs.hover(None, now) {
                    self.damage.add(self.layout.path);
                }
            }
            PointerEvent::Button {
                pressed,
                button: BUTTON_LEFT,
                x,
                y,
            } => {
                let (changed, consumed, path) = crumbs.button(x as i32, y as i32, pressed, now);

                if changed {
                    self.damage.add(self.layout.path);
                }

                if let Some(path) = path.cloned() {
                    self.navigate(path, Direction::Visit);
                }

                return consumed;
            }
            _ => {}
        }

        false
    }

    fn focused_text_edit(&mut self) -> Option<(EditTarget, &mut TextEdit)> {
        if let Some(files_app_state::window::Role::Properties(id)) = self.seat.keyboard_focus() {
            return self
                .properties
                .as_mut()
                .filter(|dialog| dialog.id == id)?
                .name_edit()
                .map(|edit| (EditTarget::Properties(id), edit));
        }

        if self.network.open() {
            return self
                .network
                .text_edit()
                .map(|edit| (EditTarget::Network, edit));
        }

        if self.menu.is_some() {
            return self
                .menu
                .as_mut()?
                .open_with
                .active_edit()
                .map(|edit| (EditTarget::OpenWith, edit));
        }

        if self.flash.open() {
            return None;
        }

        self.main_text_edit()
    }

    /// The text field open in the main window, even while a menu covers it.
    fn main_text_edit(&mut self) -> Option<(EditTarget, &mut TextEdit)> {
        active_edit(
            &mut self.ops,
            &mut self.sidebar.edits,
            &mut self.pathbar,
            &mut self.filter,
            self.picker.as_mut(),
        )
    }

    fn text_pointer(&mut self, event: stilra_app::wl::PointerEvent) -> bool {
        if self.menu.is_some() || self.flash.open() {
            return false;
        }

        if let Some(field) = self.ops.compress_credential()
            && stilra_app::text_field::pointer(field, &mut self.text, event)
        {
            self.text_edit_changed(EditTarget::Operation);
            return true;
        }

        let Some((target, edit)) = active_edit(
            &mut self.ops,
            &mut self.sidebar.edits,
            &mut self.pathbar,
            &mut self.filter,
            self.picker.as_mut(),
        ) else {
            return false;
        };

        if !stilra_app::text_field::pointer(edit, &mut self.text, event) {
            return false;
        }

        self.text_edit_changed(target);

        true
    }

    fn text_edit_changed(&mut self, target: EditTarget) {
        match target {
            EditTarget::Properties(id) => self.damage_properties(id),
            EditTarget::OpenWith => {
                if let Some(menu) = &mut self.menu {
                    menu.open_with.filter();
                    menu.damage.add(menu.area);
                }
            }
            EditTarget::Operation if self.ops.overlay() => self.damage.add(self.layout.full),
            EditTarget::Operation => self.damage.add(self.layout.list.area()),
            EditTarget::Bookmark => self.damage.add(self.layout.sidebar),
            EditTarget::Path => self.path_text_changed(true),
            EditTarget::Filter => self.path_text_changed(false),
            EditTarget::Save => {
                if let Some(picker) = &mut self.picker
                    && let Some(token) = picker.text_changed()
                {
                    self.lanes.cancel(token);
                }
                self.damage.add(self.layout.footer);
            }
            EditTarget::Network => self.invalidate(),
        }
    }

    fn text_caret_deadline(&mut self, now: u64) -> Option<u64> {
        if let Some(files_app_state::window::Role::Properties(id)) = self.seat.keyboard_focus() {
            return self
                .properties
                .as_mut()
                .filter(|dialog| dialog.id == id)?
                .caret_deadline(now);
        }

        if self.network.open() {
            if !self.input.keyboard_active {
                return None;
            }
            let (deadline, damage) = self.network.caret_deadline(now);
            if let Some(area) = damage {
                self.damage.add(area);
            }
            return deadline;
        }

        if let Some(menu) = &mut self.menu {
            let edit = menu.open_with.active_edit()?;
            let (deadline, damage) =
                stilra_app::text_field::advance(edit, menu.keyboard_focus.is_some(), now);
            if let Some(rect) = damage {
                menu.damage.add(rect);
            }

            return deadline;
        }

        if !self.input.keyboard_active {
            return None;
        }

        if let Some(field) = self.ops.compress_credential() {
            let (deadline, damage) = stilra_app::text_field::advance(field, true, now);
            if let Some(rect) = damage {
                self.damage.add(rect);
            }
            return deadline;
        }

        let (_, edit) = self.focused_text_edit()?;
        let was_idle = edit.caret_idle();
        let (deadline, damage) = edit.advance_caret(now, stilra_os_api::time::scale());

        if !was_idle && edit.caret_idle() {
            self.trace.emit(format_args!("files-caret-idle"));
        }

        if let Some(rect) = damage {
            self.damage.add(rect);
        }

        deadline
    }
}
