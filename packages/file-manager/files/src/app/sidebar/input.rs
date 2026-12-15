use super::super::{App, bindings, navigation::Direction};
use super::Action;

impl App {
    pub(in crate::app) fn sync_network_actions(&mut self) {
        use super::NetworkActions;
        let actions = if self.ops.picking_share_folder() {
            NetworkActions::LocalOnly
        } else if self.picker.is_some() || self.ops.picking_folder() {
            NetworkActions::Connect
        } else {
            NetworkActions::All
        };
        if self.sidebar.network_actions != actions {
            let destination = self.sidebar_destination();
            self.sidebar.network_actions = actions;
            self.restore_sidebar_destination(destination);
        }
    }

    pub(in crate::app) fn activate_sidebar_focus(&mut self) {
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

    pub(in crate::app) fn move_sidebar_action(&mut self, sym: u32) -> bool {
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

    pub(in crate::app) fn click_sidebar(&mut self, (x, y): (i32, i32)) {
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
            Action::ShareFolder => self.choose_shared_folder(),
            Action::Saved(uri) => self.open_network(Some(&uri)),
        }
    }
}
