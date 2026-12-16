use std::path::{Path, PathBuf};

use files_ops::fileops::{Stamp, clipboard::Clipboard, terminal};
use stilra_desktop::Launch;

use super::App;

impl App {
    pub fn run_file(&mut self, path: &Path) {
        self.launch(Launch::file(path));
    }

    pub fn run_in_terminal(&mut self, path: &Path, stamp: Stamp) {
        match terminal::prepare(&self.settings.terminal, path, stamp) {
            Ok(launch) => self.launch(launch),
            Err(error) => self.report(error.to_string()),
        }
    }

    pub fn terminal(&mut self, path: PathBuf) {
        let Some(mut launch) = Launch::from_argv(&self.settings.terminal) else {
            self.report("No terminal is configured".to_owned());
            return;
        };

        launch.command_mut().env("PWD", &path).current_dir(path);
        self.launch(launch);
    }

    pub fn new_window(&mut self) {
        self.spawn_window(self.current().to_owned());
    }

    pub fn spawn_window(&mut self, path: PathBuf) {
        self.instance.open(path);
    }

    pub fn launch(&mut self, mut launch: Launch) {
        Clipboard::detach(launch.command_mut());

        if let (Some(activation), Some(seat)) = (&self.window.activation, self.seat.wl_seat()) {
            let app_id = launch.id().to_owned();
            let app_image = launch.app_image().map(Path::to_owned);
            activation.request_with_app_image(
                seat,
                self.seat.serial(),
                Some(self.window.role.surface()),
                (&app_id, app_image.as_deref()),
                move |app, token| app.launch_prepared(launch.activation_token(token)),
            );
            return;
        }

        self.launch_prepared(launch);
    }

    fn launch_prepared(&mut self, mut launch: Launch) {
        self.instance.restore_in_child(launch.command_mut());

        if !self.lanes.launch(launch) {
            self.report("Launch queue is full".to_owned());
        }
    }
}
