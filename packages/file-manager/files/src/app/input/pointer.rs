use stilra_app::wl::{BUTTON_LEFT, BUTTON_MIDDLE, BUTTON_RIGHT, PointerEvent};
use stilra_sys::time::monotonic_ns;

use super::super::{
    App, bindings::Action, list::COLUMNS, menu::MenuKind, navigation::Direction, paint::ScrollPaint,
};

const DOUBLE_CLICK_NS: u64 = 400_000_000;

impl App {
    pub fn pointer(&mut self, event: PointerEvent) {
        if self.menu.is_none()
            && !self.flash.open()
            && self.pathbar.pointer(
                event,
                self.filter.query.as_mut(),
                &mut self.text,
                self.layout.path,
                self.window.target.scale(),
            )
        {
            self.damage.add(self.layout.path);
            return;
        }

        if !self.flash.open() && (self.file_drag_pointer(event) || self.bookmark_pointer(event)) {
            return;
        }

        match event {
            PointerEvent::Enter { x, y } | PointerEvent::Move { x, y } => {
                self.input.at = (x as i32, y as i32);
                self.hover(self.list.hit(self.layout, x as i32, y as i32));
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

    fn hover(&mut self, hovered: Option<usize>) {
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

        if !self.layout.list.area().contains(x, y) || self.menu.is_some() {
            return;
        }

        if self.settings.grid.active && self.input.mods.ctrl() {
            self.zoom_grid(if vertical < 0.0 { 1 } else { -1 });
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
                MenuKind::Place
            };
            (kind, Some(path))
        } else if self.layout.list.area().contains(x, y) {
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
                    MenuKind::Context(self.seat.serial(), false)
                };
                (menu, Some(path))
            } else {
                (MenuKind::Context(self.seat.serial(), false), None)
            }
        } else {
            return;
        };

        if let MenuKind::Context(serial, _) = kind
            && let Some(path) = target
        {
            self.probe_file_action(
                path,
                crate::app::ops_ui::ArchiveIntent::Menu((x, y), serial),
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

            if let Some(path) = self.sidebar.click(self.layout.sidebar, (x, y)) {
                self.navigate(path, Direction::Visit);
            }

            self.damage.add(self.layout.sidebar);
        } else if self.layout.columns.contains(x, y) {
            self.column_click(x, y);
        } else if let Some(index) = row {
            self.click_row(index);
        } else if self.layout.list.area().contains(x, y) {
            self.clear_sidebar_focus();
            self.list.entries.clear_selection();
            self.list_changed();
        }

        if !self.layout.header.contains(x, y) {
            self.input.header_click = None;
        }
    }

    fn header_click(&mut self, x: i32, y: i32) {
        let button = (0..9).find(|&index| self.layout.header_button(index).contains(x, y));

        match button {
            Some(0) => self.relative_navigation(Direction::Back),
            Some(1) => self.relative_navigation(Direction::Forward),
            Some(2) => self.relative_navigation(Direction::Visit),
            Some(3) => self.perform(Action::Filter),
            Some(4) => self.show_menu(
                if self.settings.grid.active {
                    MenuKind::GridMore
                } else {
                    MenuKind::More
                },
                (x, self.layout.header.bottom()),
                None,
            ),
            Some(5) => self.window.role.toplevel().set_minimized(),
            Some(6) => self.window.closed = true,
            Some(7) => self.set_grid(false),
            Some(8) => self.set_grid(true),
            _ if self.layout.path.contains(x, y) => {
                if self.filter.query.is_none()
                    && let Some(path) = self.pathbar.target(x, y)
                {
                    self.navigate(path, Direction::Visit);
                } else {
                    self.perform(Action::EditPath);
                }
            }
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

    fn column_click(&mut self, x: i32, y: i32) {
        if let Some(((column, _), _)) = COLUMNS
            .into_iter()
            .zip(self.layout.fields(self.layout.columns))
            .find(|(_, area)| area.contains(x, y))
        {
            self.sort_by(column);
        }
    }

    fn click_row(&mut self, index: usize) {
        self.clear_sidebar_focus();
        let mods = self.input.mods;
        self.list
            .choose(index, self.layout, mods.ctrl(), mods.shift());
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
