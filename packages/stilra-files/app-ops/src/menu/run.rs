use std::path::PathBuf;

use stilra_desktop_entries::Launch;

use files_app_state::{App, Host};

use super::Custom;

pub trait MenuRunImpl {
    fn run_custom(&mut self, action: &Custom, path: Option<PathBuf>, folder: bool);
}

impl<D: Host> MenuRunImpl for App<D> {
    /// Starts a configured action on the item, or on the current folder without one.
    fn run_custom(&mut self, action: &Custom, path: Option<PathBuf>, folder: bool) {
        let folder = folder || path.is_none();
        let path = path.unwrap_or_else(|| self.current().to_owned());
        let (argv, cwd) = action.argv(&path, folder);

        let Some(mut launch) = Launch::from_argv(&argv) else {
            self.report(format!("{} has no command", action.label));
            return;
        };

        launch.command_mut().current_dir(cwd);
        self.launch(launch);
    }
}
