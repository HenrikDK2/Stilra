use std::{path::PathBuf, process::Stdio};

use files_ops::fileops::clipboard::Clipboard;
use stilra_desktop::Launch;

use super::App;

impl App {
    pub fn terminal(&mut self, path: PathBuf) {
        let Some(mut launch) = Launch::from_argv(&self.settings.terminal).map(Launch::detached)
        else {
            return;
        };
        launch
            .command_mut()
            .env("PWD", &path)
            .current_dir(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null());
        self.launch(launch);
    }

    pub fn new_window(&mut self) {
        self.spawn_window(self.current().to_owned());
    }

    pub fn spawn_window(&mut self, path: PathBuf) {
        // Resolve the running executable when the operations lane spawns it.
        let mut launch = Launch::new("/proc/self/exe")
            .arg("--config")
            .arg(&self.config)
            .arg(path)
            .detached();
        if let Err(error) = self.clipboard.share(launch.command_mut()) {
            self.report(format!("Could not share clipboard: {error}"));
            return;
        }

        self.launch_prepared(launch);
    }

    pub fn launch(&mut self, mut launch: Launch) {
        Clipboard::detach(launch.command_mut());
        self.launch_prepared(launch);
    }

    fn launch_prepared(&mut self, mut launch: Launch) {
        if let Some(signals) = &self.services.signals {
            signals.restore_in_child(launch.command_mut());
        }

        if !self.lanes.launch(launch) {
            self.report("Launch queue is full".to_owned());
        }
    }
}
