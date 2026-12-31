use super::Settings;

impl Settings {
    pub fn action_setting(&mut self, id: &str, key: &str, value: &str) -> bool {
        files_menu::custom::apply_action_setting(&mut self.actions, id, key, value)
    }

    pub fn menu_setting(&mut self, key: &str, value: &str) -> bool {
        files_menu::custom::apply_menu_setting(&mut self.menu, key, value)
    }

    pub fn finish_actions(&mut self) -> bool {
        let (missing, unknown) = files_menu::custom::finish_actions(&mut self.actions, &self.menu);
        for id in &missing {
            stilra_log::warn!("config", "files: action {id} has no command");
        }

        for id in &unknown {
            stilra_log::warn!("config", "files: menu names unknown action {id}");
        }
        missing.is_empty() && unknown.is_empty()
    }
}
