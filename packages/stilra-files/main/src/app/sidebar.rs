mod bookmarks_drag;
mod bookmarks_glue;
mod devices_glue;

pub(super) use files_sidebar::{
    Action, DEFAULT_WIDTH, Destination, LIST_MIN, ROW_HEIGHT, Sidebar, WIDTHS, bookmarks,
};
use stilra_app::wl::PointerEvent;

use super::{App, bindings, navigation::Direction, theme::Animations};

impl App {
    pub(super) fn advance_sidebar(&mut self, now: u64) {
        let animate = self.settings.animations == Animations::On;
        let current = self.navigation.history.path();
        let area = self.layout.sidebar;
        let outcome = self.sidebar.advance(area, current, now, animate);

        if let Some(index) = outcome.entered
            && self.input.sidebar_focused
        {
            self.input.sidebar_cursor = index;
            self.input.sidebar_action = false;
        }
        if outcome.scroll_or_section {
            self.damage.add(area);
            self.refresh_main_feedback();
        }
        if outcome.damaged {
            self.damage.add(area);
        }
    }

    pub(super) fn sync_sharing_menu(&mut self) {
        self.sidebar.sharing_menu = self.picker.is_none() && !self.ops.picking_folder();
    }

    pub(super) fn activate_sidebar_focus(&mut self) {
        if self.input.sidebar_action
            && self
                .sidebar
                .empty_keyboard_target(self.layout.sidebar, self.input.sidebar_cursor)
        {
            self.confirm_empty_trash();
            return;
        }

        self.damage.add(self.layout.sidebar);

        if let Some(action) = self.sidebar.keyboard_target(
            self.layout.sidebar,
            self.input.sidebar_cursor,
            self.animation_time(),
        ) {
            self.activate_sidebar(action);
        }
    }

    pub(super) fn move_sidebar_action(&mut self, sym: u32) -> bool {
        if self.input.sidebar_focused
            && matches!(sym, bindings::LEFT | bindings::RIGHT)
            && self
                .sidebar
                .empty_keyboard_target(self.layout.sidebar, self.input.sidebar_cursor)
        {
            self.input.sidebar_action = sym == bindings::RIGHT;
            self.damage.add(self.layout.sidebar);
            return true;
        }

        false
    }

    pub(super) fn click_sidebar(&mut self, (x, y): (i32, i32)) {
        if self.sidebar.empty_trash_at(self.layout.sidebar, (x, y)) {
            self.confirm_empty_trash();
            return;
        }

        self.input.sidebar_focused = true;
        self.input.sidebar_cursor = self
            .sidebar
            .cursor_at(self.layout.sidebar, (x, y))
            .unwrap_or(0);

        if let Some(action) = self
            .sidebar
            .click(self.layout.sidebar, (x, y), self.animation_time())
        {
            self.activate_sidebar(action);
        }

        self.damage.add(self.layout.sidebar);
    }

    fn activate_sidebar(&mut self, action: Action) {
        match action {
            Action::Open(path) => self.navigate(path, Direction::Visit),
            Action::Network => self.open_network(None),
            Action::Saved(uri) => self.open_network(Some(&uri)),
        }
    }

    pub(super) fn reveal_sidebar_focus(&mut self) {
        let area = self.layout.sidebar;
        self.input.sidebar_cursor = self.sidebar.keyboard_index(area, self.input.sidebar_cursor);
        self.sidebar
            .reveal(area, self.input.sidebar_cursor, self.animation_time());
        self.damage.add(area);
    }

    pub(super) fn scroll_sidebar(&mut self, event: PointerEvent) {
        self.set_keyboard_navigation(false);
        let area = self.layout.sidebar;
        let animate = self.animation_time().is_some();
        if self.sidebar.scroll_input(area, animate, event) {
            self.damage.add(area);
            self.refresh_main_feedback();
        }
    }

    pub(super) fn sidebar_destination(&self) -> Option<Destination> {
        if !self.input.sidebar_focused {
            return None;
        }
        self.sidebar
            .destination_at(self.layout.sidebar, self.input.sidebar_cursor)
    }

    pub(super) fn restore_sidebar_destination(&mut self, destination: Option<Destination>) {
        if let Some(destination) = destination {
            let area = self.layout.sidebar;
            if let Some(index) = self.sidebar.destination_index(area, &destination) {
                self.input.sidebar_cursor = index;
            } else {
                self.input.sidebar_action = false;
                self.input.sidebar_cursor =
                    self.sidebar.keyboard_index(area, self.input.sidebar_cursor);
            }
            if self.input.keyboard_navigation() {
                self.reveal_sidebar_focus();
            }
        }
        self.drop_layout_changed();
        self.refresh_main_feedback();
    }
}
