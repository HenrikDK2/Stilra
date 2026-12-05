use std::{
    io,
    process::{Child, Command, Stdio},
};

use stilra_sys::event::Signals;

/// Closing the inherited pipe lets the agent cancel its helper and unregister.
#[derive(Default)]
pub(super) struct Agent {
    enabled: bool,
    child: Option<Child>,
}

impl Agent {
    pub fn configure(&mut self, enabled: bool, socket: &str, signals: &Signals) -> io::Result<()> {
        if enabled == self.enabled {
            return Ok(());
        }

        self.enabled = enabled;
        self.stop();

        if enabled {
            let sibling = std::env::current_exe()?.with_file_name("stilra-polkit");

            let path = if super::is_executable(&sibling) {
                Some(sibling)
            } else {
                super::executable("stilra-polkit")
            };

            if let Some(path) = path {
                let mut command = Command::new(path);
                command
                    .arg("--watch-parent")
                    .stdin(Stdio::piped())
                    .envs(super::SESSION_ENV)
                    .env("WAYLAND_DISPLAY", socket);
                signals.restore_in_child(&mut command);
                self.child = Some(command.spawn()?);
            } else {
                stilra_log::info!(
                    "startup",
                    binary = "stilra-polkit",
                    "optional binary missing"
                );
            }
        }

        Ok(())
    }

    pub fn reap(&mut self) {
        if let Some(child) = &mut self.child
            && matches!(child.try_wait(), Ok(Some(_)))
        {
            self.child = None;
        }
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            drop(child.stdin.take());
            let _ = child.wait();
        }
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        self.stop();
    }
}
