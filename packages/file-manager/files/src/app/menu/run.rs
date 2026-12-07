use std::path::PathBuf;

use stilra_desktop::Launch;

use super::{super::App, Custom};

impl App {
    /// Starts a configured action on the item, or on the current folder without one.
    pub(in crate::app) fn run_custom(
        &mut self,
        action: &Custom,
        path: Option<PathBuf>,
        folder: bool,
    ) {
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
