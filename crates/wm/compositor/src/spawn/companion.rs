use std::{
    ffi::OsString,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
};

use wm_sys::event::Signals;

pub struct Companion {
    name: &'static str,
    args: Option<Vec<OsString>>,
    child: Option<Child>,
    retried: bool,
}

impl Companion {
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            args: None,
            child: None,
            retried: false,
        }
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn start(&mut self, socket: &str, signals: &Signals) -> std::io::Result<()> {
        let sibling = std::env::current_exe()?.with_file_name(self.name);
        let binary = if sibling
            .metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        {
            sibling
        } else {
            PathBuf::from(self.name)
        };
        let mut cmd = Command::new(binary);
        cmd.args(self.args.as_ref().unwrap())
            .env("WAYLAND_DISPLAY", socket)
            .env_remove("WAYLAND_SOCKET")
            .stdin(Stdio::null());
        signals.restore_in_child(&mut cmd);
        self.child = Some(cmd.spawn()?);

        Ok(())
    }

    pub fn configure(
        &mut self,
        args: Option<Vec<OsString>>,
        socket: &str,
        signals: &Signals,
    ) -> std::io::Result<()> {
        if args == self.args {
            return Ok(());
        }

        self.stop();
        self.args = args;
        self.retried = false;

        if self.args.is_some() && self.start(socket, signals).is_err() {
            self.retried = true;
            self.start(socket, signals)?;
        }

        Ok(())
    }

    pub fn reap(&mut self, socket: &str, signals: &Signals) -> std::io::Result<()> {
        if let Some(child) = &mut self.child
            && let Some(status) = child.try_wait()?
        {
            self.child = None;

            if self.retried {
                return Err(std::io::Error::other(format!("exited with {status}")));
            }

            self.retried = true;
            self.start(socket, signals)?;
        }

        Ok(())
    }
}

impl Drop for Companion {
    fn drop(&mut self) {
        self.stop();
    }
}
