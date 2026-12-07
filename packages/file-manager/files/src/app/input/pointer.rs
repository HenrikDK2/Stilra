use stilra_app::wl::{BUTTON_LEFT, BUTTON_MIDDLE, BUTTON_RIGHT, PointerEvent};
use stilra_sys::time::monotonic_ns;

use super::super::{
    App, bindings::Action, grid::Zoom, layout::HeaderButton, menu::MenuKind, navigation::Direction,
    paint::ScrollPaint,
};

const DOUBLE_CLICK_NS: u64 = 400_000_000;

impl App {
    pub fn pointer(&mut self, event: PointerEvent) {
        if self.details_pointer(event) {
            self.update_main_feedback(event);
            return;
        }

        if matches!(event, PointerEvent::Button { pressed: true, .. })
            && std::mem::take(&mut self.input.sidebar_action)
        {
            self.damage.add(self.layout.sidebar);
        }

        if self.pending_menu.is_some()
            && matches!(event, PointerEvent::Button { pressed: true, .. })
        {
            self.hide_menu();
        }

        let (consumed, activated) = self.update_main_feedback(event);

        if activated && let Some((x, y)) = event.position() {
            self.click(BUTTON_LEFT, x as i32, y as i32);
            self.refresh_main_feedback();
        }

        if consumed {
            return;
        }

        if self.text_pointer(event) {
            return;
        }

        self.item_click_pointer(event);

        if self.picker.is_none()
            && !self.flash.open()
            && (self.file_drag_pointer(event) || self.bookmark_pointer(event))
        {
            return;
        }

        if self.path_pointer(event) {
            self.input.header_click = None;
            return;
        }

        match event {
            PointerEvent::Enter { x, y } | PointerEvent::Move { x, y } => {
                if self.picker.is_some()
                    && (self
                        .layout
                        .footer
                        .contains(self.input.at.0, self.input.at.1)
                        || self.layout.footer.contains(x as i32, y as i32))
                {
                    self.damage.add(self.layout.footer);
                }

                self.input.at = (x as i32, y as i32);
                self.hover(self.hovered_pointer_row());
            }
            PointerEvent::Leave => self.hover(None),
            PointerEvent::Scroll { vertical } => self.scroll(vertical),
            PointerEvent::Button {
                pressed: true,
                button,
                x,
                y,
            } => self.click(button, x as i32, y as i32),
            _ => {}
        }
    }

    pub(super) fn hover(&mut self, hovered: Option<usize>) {
        if hovered == self.list.hovered {
            return;
        }

        let previous = std::mem::replace(&mut self.list.hovered, hovered);

        if self
            .window
            .viewport
            .as_ref()
            .is_some_and(|view| view.active())
            && let ScrollPaint::Copy { pending } = &mut self.scroll_paint
        {
            *pending = true;
            return;
        }

        for index in [previous, hovered].into_iter().flatten() {
            self.damage.add(
                self.layout
                    .list
                    .cell(index, self.list.scroll)
                    .intersection(self.layout.list.area()),
            );
        }
    }

    fn scroll(&mut self, vertical: f64) {
        if self.flash_scroll(vertical) {
            return;
        }

        let (x, y) = self.input.at;

        if !self.layout.items.contains(x, y) || self.menu.is_some() {
            return;
        }

        if self.input.mods.ctrl() {
            if vertical != 0.0 {
                self.zoom_items(if vertical < 0.0 { Zoom::In } else { Zoom::Out });
            }

            return;
        }

        let previous = self.list.scroll;
        self.list.scroll = self.layout.list.scroll_by(
            self.list.entries.visible().len(),
            previous,
            vertical,
            &mut self.input.scroll_rest,
        );

        if self.list.scroll != previous {
            self.list.hovered = self.list.hit(self.layout, x, y);

            if let ScrollPaint::Copy { pending } = &mut self.scroll_paint {
                *pending = true;
            } else {
                self.damage.add(self.layout.list.area());
            }
        }
    }

    fn click(&mut self, button: u32, x: i32, y: i32) {
        if self.picker.is_some() && (button != BUTTON_LEFT || self.picker_click(x, y)) {
            return;
        }

        if self.flash_click(button == BUTTON_LEFT, x, y) {
            return;
        }

        let at = (x, y);

        if self.menu.is_some() {
            self.hide_menu();
            return;
        }

        let row = self.list.hit(self.layout, x, y);

        if button == BUTTON_RIGHT {
            self.context(at, row);
        } else if button == BUTTON_MIDDLE {
            if let Some((path, kind)) = row.and_then(|index| self.row_path(index))
                && kind.is_directory()
            {
                self.spawn_window(path);
            }
        } else if button == BUTTON_LEFT {
            self.primary_click(at, row);
        }
    }

    fn context(&mut self, (x, y): (i32, i32), row: Option<usize>) {
        if self.bookmark_context((x, y)) {
            return;
        }

        let (kind, target) = if self.layout.sidebar.contains(x, y) {
            let Some(path) = self.sidebar.target(self.layout.sidebar, (x, y)) else {
                return;
            };

            let kind = if self.sidebar.drive_at(self.layout.sidebar, (x, y)).is_some() {
                MenuKind::Device
            } else {
                MenuKind::Place {
                    empty_trash: self.sidebar.offers_empty_trash(&path),
                }
            };
            (kind, Some(path))
        } else if self.layout.items.contains(x, y) {
            self.clear_sidebar_focus();

            if let Some(index) = row
                && let Some((path, kind)) = self.row_path(index)
            {
                if !self
                    .list
                    .entries
                    .selected(self.list.entries.visible()[index])
                {
                    self.list.choose(index, self.layout, false, false);
                    self.list_changed();
                }

                let menu = if kind.is_directory() {
                    MenuKind::Folder
                } else {
                    MenuKind::Context {
                        press_serial: self.seat.serial(),
                        runnable: false,
                    }
                };
                (menu, Some(path))
            } else {
                (
                    MenuKind::Empty {
                        show_sort: self.settings.grid.active,
                    },
                    None,
                )
            }
        } else {
            return;
        };

        if let MenuKind::Context { press_serial, .. } = kind
            && let Some(path) = target
        {
            self.probe_file_action(
                path,
                crate::app::ops_ui::ArchiveIntent::Menu((x, y), press_serial),
            );
        } else {
            self.show_menu(kind, (x, y), target);
        }
    }

    pub(in crate::app) fn primary_click(&mut self, (x, y): (i32, i32), row: Option<usize>) {
        if self.operation_click(x, y) {
            return;
        }

        if self.layout.header.contains(x, y) {
            self.header_click(x, y);
        } else if self.layout.sidebar.contains(x, y) {
            if self.sidebar.empty_trash_at(self.layout.sidebar, (x, y)) {
                self.confirm_empty_trash();
                return;
            }

            self.input.sidebar_focused = true;
            self.input.sidebar_cursor = self
                .sidebar
                .cursor_at(self.layout.sidebar, (x, y))
                .unwrap_or(0);

            if let Some(path) =
                self.sidebar
                    .click(self.layout.sidebar, (x, y), self.animation_time())
            {
                self.navigate(path, Direction::Visit);
            }

            self.damage.add(self.layout.sidebar);
        } else if let Some(index) = row {
            self.click_row(index);
        } else if self.layout.items.contains(x, y) {
            self.clear_sidebar_focus();
            self.list.entries.clear_selection();
            self.list_changed();
        }

        if !self.layout.header.contains(x, y) {
            self.input.header_click = None;
        }
    }

    fn header_click(&mut self, x: i32, y: i32) {
        if let Some(view) = self.view_toggle.hit(self.layout.view_toggle(), x, y) {
            self.set_grid(view == 1);
            return;
        }

        let button = self.layout.header_button_at(x, y);

        if button.is_some_and(|button| !self.header_button_enabled(button)) {
            return;
        }

        match button {
            Some(HeaderButton::Back) => self.relative_navigation(Direction::Back),
            Some(HeaderButton::Forward) => self.relative_navigation(Direction::Forward),
            Some(HeaderButton::Up) => self.relative_navigation(Direction::Visit),
            Some(HeaderButton::Search) => self.perform(Action::Filter),
            Some(HeaderButton::Minimize) => self.window.role.toplevel().set_minimized(),
            Some(HeaderButton::Close) => self.window.closed = true,
            _ if self.layout.path.contains(x, y) => self.perform(Action::EditPath),
            _ => {
                let now = monotonic_ns();

                if self
                    .input
                    .header_click
                    .replace(now)
                    .is_some_and(|previous| now - previous <= DOUBLE_CLICK_NS)
                {
                    self.input.header_click = None;

                    if self.window.maximized {
                        self.window.role.toplevel().unset_maximized();
                    } else {
                        self.window.role.toplevel().set_maximized();
                    }
                } else if let Some(seat) = self.seat.wl_seat() {
                    self.window.role.toplevel()._move(seat, self.seat.serial());
                }
            }
        }
    }

    fn click_row(&mut self, index: usize) {
        self.clear_sidebar_focus();
        let mods = self.input.mods;
        let multiple = self
            .picker
            .as_ref()
            .is_none_or(|picker| picker.mode().multiple_selection());
        self.list.choose(
            index,
            self.layout,
            multiple && mods.ctrl(),
            multiple && mods.shift(),
        );
        let now = monotonic_ns();
        let twice = self
            .input
            .last_click
            .take()
            .is_some_and(|(previous, time)| previous == index && now - time <= DOUBLE_CLICK_NS);
        if !mods.ctrl() && !mods.shift() && (self.settings.single_click || twice) {
            self.open_row(index);
        } else {
            self.input.last_click = Some((index, now));
        }

        self.list_changed();
    }
}
