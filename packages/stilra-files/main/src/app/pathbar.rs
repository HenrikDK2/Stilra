mod crumbs;
mod edit;
mod query;

use std::path::{Path, PathBuf};

use files_ops::loader::PathQuery;

use stilra_app::{
    ui::{
        Brush, IconKind, Rect, Scale, TextEdit,
        text::{Style, Text},
        widgets::{Breadcrumb, Crumb, TextField},
    },
    wl::{BUTTON_LEFT, PointerEvent},
};

use stilra_sys::time::monotonic_ns;

use super::navigation::Direction;
use edit::active_edit;

#[derive(Default)]
pub(super) struct PathBar {
    pub edit: Option<TextEdit>,
    pub failed: bool,
    request: u64,
    attempted_completion: bool,
    pub needs_frame: bool,
    crumbs: Breadcrumb<PathBuf>,
}

const ENTRY_STYLE: Style = Style::new(14, 450);

impl PathBar {
    pub fn edit(&mut self, path: &Path) {
        self.crumbs.clear_pointer();
        self.invalidate_completion();
        let mut edit = TextEdit::new(path.to_string_lossy().into_owned(), 0);
        edit.end();
        self.edit = Some(edit);
        self.failed = false;
    }

    pub fn invalidate_completion(&mut self) {
        self.request = self.request.wrapping_add(1);
        self.attempted_completion = false;
    }

    /// Try plain Tab once per edited prefix. The next Tab can still leave
    /// the editor, including when a match is ambiguous or the disk is slow.
    pub fn can_complete(&self, current: &Path) -> bool {
        !self.attempted_completion
            && self.edit.as_ref().is_some_and(|edit| {
                let value = edit.value();
                !super::network::is_address(value)
                    && !matches!(value.rsplit('/').next(), Some("" | "." | ".."))
                    && value != current.to_string_lossy()
            })
    }

    pub fn query_active(&self, query: &PathQuery) -> bool {
        self.request == query.request
            && self
                .edit
                .as_ref()
                .is_some_and(|edit| edit.value() == query.value)
    }

    pub fn drop_target(&self, x: i32, y: i32) -> Option<(Rect, &Path)> {
        if self.edit.is_some() {
            return None;
        }

        self.crumbs
            .hit_region(x, y)
            .map(|(area, path)| (area, path.as_path()))
    }

    pub fn layout(&mut self, area: Rect, path: &Path, text: &mut Text, scale: Scale) {
        crumbs::layout(
            self,
            area,
            path,
            stilra_os::xdg::home().as_deref(),
            text,
            scale,
        );
    }

    pub fn paint(
        &self,
        brush: &mut Brush,
        (area, filter, focused): (Rect, Option<&TextEdit>, bool),
        (now, drop): (u64, Option<Rect>),
    ) {
        if let Some(edit) = self.edit.as_ref().or(filter) {
            let invalid = self.failed && self.edit.is_some();

            let placeholder = if self.edit.is_some() {
                ""
            } else {
                "Filter files…"
            };
            TextField::new(area)
                .card()
                .rounded(9, 6)
                .style(ENTRY_STYLE)
                .placeholder(placeholder)
                .error(invalid)
                .paint(brush, edit, focused);
        } else {
            self.crumbs.paint(brush, now, drop);
        }
    }

    pub fn moving(&self, now: u64) -> bool {
        self.crumbs.moving(now)
    }
}

#[derive(Clone, Copy)]
pub(super) enum EditTarget {
    Properties(u64),
    OpenWith,
    Operation,
    Bookmark,
    Path,
    Filter,
    Save,
    Network,
}

impl super::App {
    pub(super) fn path_pointer(&mut self, event: PointerEvent) -> bool {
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

    pub(super) fn focused_text_edit(&mut self) -> Option<(EditTarget, &mut TextEdit)> {
        if let Some(super::window::Role::Properties(id)) = self.seat.keyboard_focus() {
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
    pub(super) fn main_text_edit(&mut self) -> Option<(EditTarget, &mut TextEdit)> {
        active_edit(
            &mut self.ops,
            &mut self.sidebar.edits,
            &mut self.pathbar,
            &mut self.filter,
            self.picker.as_mut(),
        )
    }

    pub(super) fn text_pointer(&mut self, event: stilra_app::wl::PointerEvent) -> bool {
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

    pub(super) fn text_edit_changed(&mut self, target: EditTarget) {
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

    pub(super) fn text_caret_deadline(&mut self, now: u64) -> Option<u64> {
        if let Some(super::window::Role::Properties(id)) = self.seat.keyboard_focus() {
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
        let (deadline, damage) = edit.advance_caret(now, stilra_os::time::scale());

        if !was_idle && edit.caret_idle() {
            self.trace.emit(format_args!("files-caret-idle"));
        }

        if let Some(rect) = damage {
            self.damage.add(rect);
        }

        deadline
    }
}

#[cfg(test)]
mod tests;
