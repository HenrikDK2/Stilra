pub(super) use files_dialogs::layout::{HeaderButton, Layout, details_layout};

use super::App;

impl App {
    pub(super) fn header_button_enabled(&self, button: HeaderButton) -> bool {
        let history = &self.navigation.history;

        match button {
            HeaderButton::Back => history.back().is_some(),
            HeaderButton::Forward => history.forward().is_some(),
            HeaderButton::Up => history.path().parent().is_some(),
            HeaderButton::Search | HeaderButton::Minimize | HeaderButton::Close => true,
        }
    }
}
