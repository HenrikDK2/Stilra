use std::{
    io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use files_app_ops::prelude::*;
use files_ops::{
    fileops::{Stamp, clipboard::Clipboard, terminal},
    lanes::Check,
};
use stilra_desktop::Launch;

use super::App;

/// How long a closing window waits for a confirmed Run to start.
const RUN_CLOSE_WAIT_NS: u64 = 5_000_000_000;

/// Capture the file identity and metadata of a regular executable before asking the user.
pub(crate) fn stamp_run_target(path: &Path) -> io::Result<Stamp> {
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.mode() & 0o111 == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Target is not a regular executable file",
        ));
    }
    Ok(Stamp::from(&meta))
}

/// Ensure the confirmed executable was not replaced, modified, or turned into a symlink.
pub(crate) fn verify_run_stamp(path: &Path, expected: Stamp) -> io::Result<()> {
    let current = stamp_run_target(path)?;
    if current != expected {
        return Err(io::Error::other("The file changed before it could be run"));
    }
    Ok(())
}

pub(in crate::app) trait LaunchImpl {
    fn run_file(&mut self, path: &Path, stamp: Stamp);
    fn run_in_terminal(&mut self, path: &Path, stamp: Stamp);
    fn terminal(&mut self, path: PathBuf);
    fn new_window(&mut self);
    fn spawn_window(&mut self, path: PathBuf);
    fn launch(&mut self, launch: Launch);
    /// Starts `launch`; a confirmed Run's `check` is made on the lane right before it.
    fn launch_checked(&mut self, launch: Launch, check: Option<Check>);
    fn launch_prepared(&mut self, launch: Launch, check: Option<Check>);
    /// The deadline until which closing waits for a confirmed Run to start.
    fn finish_runs_on_close(&mut self, now_ns: u64) -> Option<u64>;
}

impl LaunchImpl for files_app_state::App<App> {
    fn run_file(&mut self, path: &Path, stamp: Stamp) {
        if let Err(error) = verify_run_stamp(path, stamp) {
            self.report(error.to_string());
            return;
        }

        let confirmed = path.to_owned();
        let check: Check = Box::new(move || verify_run_stamp(&confirmed, stamp));

        if self.lanes.program(path.to_owned(), check) {
            self.services.runs_pending += 1;
        } else {
            self.report("Launch queue is full".to_owned());
        }
    }

    fn run_in_terminal(&mut self, path: &Path, stamp: Stamp) {
        match terminal::prepare(&self.settings.terminal, path, stamp) {
            Ok(launch) => self.launch(launch),
            Err(error) => self.report(error.to_string()),
        }
    }

    fn terminal(&mut self, path: PathBuf) {
        let Some(mut launch) = Launch::from_argv(&self.settings.terminal) else {
            self.report("No terminal is configured".to_owned());
            return;
        };

        launch.command_mut().env("PWD", &path).current_dir(path);
        self.launch(launch);
    }

    fn new_window(&mut self) {
        self.spawn_window(self.current().to_owned());
    }

    fn spawn_window(&mut self, path: PathBuf) {
        self.instance.open(path);
    }

    fn launch(&mut self, launch: Launch) {
        self.launch_checked(launch, None);
    }

    fn launch_checked(&mut self, mut launch: Launch, check: Option<Check>) {
        Clipboard::detach(launch.command_mut());

        // A closing window asks for no token: the start must not depend on the answer.
        if !self.window.closed
            && let (Some(activation), Some(seat)) = (&self.window.activation, self.seat.wl_seat())
        {
            let app_id = launch.id().to_owned();
            let app_image = launch.app_image().map(Path::to_owned);
            activation.request_with_app_image(
                seat,
                self.seat.serial(),
                Some(self.window.role.surface()),
                (&app_id, app_image.as_deref()),
                move |app, token| app.0.launch_prepared(launch.activation_token(token), check),
            );
            return;
        }

        self.launch_prepared(launch, check);
    }

    fn launch_prepared(&mut self, mut launch: Launch, check: Option<Check>) {
        self.instance.restore_in_child(launch.command_mut());

        let Some(check) = check else {
            if !self.lanes.launch(launch) {
                self.report("Launch queue is full".to_owned());
            }

            return;
        };

        if !self.lanes.run(launch, check) {
            self.services.runs_pending -= 1;
            self.report("Launch queue is full".to_owned());
        }

        // Only now: a waiting copy started first would delay the app until it ends.
        if !self.window.closed {
            self.start_operation();
        }
    }

    fn finish_runs_on_close(&mut self, now_ns: u64) -> Option<u64> {
        if self.services.runs_pending == 0 {
            return None;
        }

        let due = *self
            .services
            .runs_close_due_ns
            .get_or_insert(now_ns + RUN_CLOSE_WAIT_NS);

        (now_ns < due).then_some(due)
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )]

    use super::{stamp_run_target, verify_run_stamp};
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };

    #[test]
    fn run_stamp_rejects_replacement_modification_and_symlink_swap() {
        let dir = std::env::temp_dir().join(format!("stilra-run-stamp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let target = dir.join("tool.sh");
        fs::write(&target, "#!/bin/sh\necho ok\n").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();

        let stamp = stamp_run_target(&target).unwrap();
        verify_run_stamp(&target, stamp).unwrap();

        // Replace with a different payload before confirmation finishes.
        let evil = dir.join("evil.sh");
        fs::write(&evil, "#!/bin/sh\necho pwned\n").unwrap();
        fs::set_permissions(&evil, fs::Permissions::from_mode(0o755)).unwrap();
        fs::rename(&evil, &target).unwrap();
        assert!(verify_run_stamp(&target, stamp).is_err());

        // Swapping to a symlink must also be rejected.
        let new_stamp = stamp_run_target(&target).unwrap();
        fs::remove_file(&target).unwrap();
        symlink("/bin/sh", &target).unwrap();
        assert!(stamp_run_target(&target).is_err());
        assert!(verify_run_stamp(&target, new_stamp).is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
