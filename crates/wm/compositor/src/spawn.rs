use std::{
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
};
use wm_sys::event::Signals;
pub struct Programs {
    terminal: Option<Command>,
    launcher: Option<Command>,
    children: Vec<Child>,
    pub signals: Signals,
}
impl Programs {
    pub fn new(terminal: String, launcher: String, socket: String) -> std::io::Result<Self> {
        let signals = Signals::new()?;
        let mut programs = Self {
            terminal: None,
            launcher: None,
            children: Vec::new(),
            signals,
        };
        programs.configure(&terminal, &launcher, &socket);
        Ok(programs)
    }
    pub fn configure(&mut self, terminal: &str, launcher: &str, socket: &str) {
        let command = |spec: &str| {
            let mut args = spec.split_whitespace();
            let exe = args.next()?;
            // Resolve once: an absent launcher must never incur a fork or PATH search on a shortcut.
            let executable = if exe.contains('/') {
                PathBuf::from(exe)
            } else {
                std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
                    .map(|dir| dir.join(exe))
                    .find(|path| {
                        path.metadata()
                            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
                    })?
            };
            let mut cmd = Command::new(executable);
            cmd.args(args)
                .env("WAYLAND_DISPLAY", socket)
                .env_remove("WAYLAND_SOCKET")
                .stdin(Stdio::null())
                .stdout(Stdio::null());
            self.signals.restore_in_child(&mut cmd);
            Some(cmd)
        };
        self.terminal = command(terminal);
        self.launcher = command(launcher);
    }
    pub fn launch(&mut self, terminal: bool) -> std::io::Result<u32> {
        let cmd = if terminal {
            &mut self.terminal
        } else {
            &mut self.launcher
        };
        let child = cmd.as_mut().ok_or(std::io::ErrorKind::NotFound)?.spawn()?;
        let pid = child.id();
        self.children.push(child);
        Ok(pid)
    }
    pub fn reap(&mut self) {
        self.children
            .retain_mut(|c| matches!(c.try_wait(), Ok(None)));
    }
}
