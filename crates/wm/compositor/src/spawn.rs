use std::{
    ffi::OsStr,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
};
use wm_sys::event::Signals;
pub struct Programs {
    terminal: Option<Command>,
    launcher: Option<Command>,
    children: Vec<Child>,
    socket: String,
    wallpaper_args: Option<Vec<String>>,
    wallpaper_child: Option<Child>,
    retried: bool,
    pub signals: Signals,
    display: Option<(String, PathBuf)>,
}
impl Programs {
    pub fn new(
        signals: Signals,
        terminal: String,
        launcher: String,
        socket: String,
        display: Option<(&str, &std::path::Path)>,
    ) -> Self {
        let mut programs = Self {
            terminal: None,
            launcher: None,
            children: Vec::new(),
            socket: socket.clone(),
            wallpaper_args: None,
            wallpaper_child: None,
            retried: false,
            signals,
            display: display.map(|(name, auth)| (name.to_owned(), auth.to_owned())),
        };
        programs.configure(&terminal, &launcher, &socket);
        programs
    }
    pub fn configure(&mut self, terminal: &str, launcher: &str, socket: &str) {
        let command = |spec: &str| {
            let words = wm_core::config::command_words(spec).ok()?;
            let mut args = words.iter();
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
            let cmd = self.command(executable.as_os_str(), args, socket);
            Some(cmd)
        };
        (self.terminal, self.launcher) = (command(terminal), command(launcher));
    }
    fn command(
        &self,
        executable: &OsStr,
        args: impl IntoIterator<Item = impl AsRef<OsStr>>,
        socket: &str,
    ) -> Command {
        let mut cmd = Command::new(executable);
        if let Some((display, auth)) = &self.display {
            cmd.env("DISPLAY", display).env("XAUTHORITY", auth);
        } else {
            cmd.env_remove("DISPLAY");
        }
        cmd.args(args)
            .env("WAYLAND_DISPLAY", socket)
            .env_remove("WAYLAND_SOCKET")
            .stdin(Stdio::null())
            .stdout(Stdio::null());
        self.signals.restore_in_child(&mut cmd);
        cmd
    }
    pub fn start(&mut self, words: &[String], socket: &str) -> std::io::Result<u32> {
        let child = self
            .command(words[0].as_ref(), &words[1..], socket)
            .spawn()?;
        let pid = child.id();
        self.children.push(child);
        Ok(pid)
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
    fn stop_wallpaper(&mut self) {
        if let Some(mut child) = self.wallpaper_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    fn start_wallpaper(&mut self) -> std::io::Result<()> {
        let sibling = std::env::current_exe()?.with_file_name("wallpaper");
        let binary = if sibling
            .metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        {
            sibling
        } else {
            PathBuf::from("wallpaper")
        };
        let mut cmd = Command::new(binary);
        cmd.args(self.wallpaper_args.as_ref().unwrap())
            .env("WAYLAND_DISPLAY", &self.socket)
            .env_remove("WAYLAND_SOCKET")
            .stdin(Stdio::null());
        self.signals.restore_in_child(&mut cmd);
        self.wallpaper_child = Some(cmd.spawn()?);
        Ok(())
    }
    pub fn wallpaper(&mut self, args: Option<Vec<String>>) -> std::io::Result<()> {
        if args == self.wallpaper_args {
            return Ok(());
        }
        self.stop_wallpaper();
        self.wallpaper_args = args;
        self.retried = false;
        if self.wallpaper_args.is_some() && self.start_wallpaper().is_err() {
            self.retried = true;
            self.start_wallpaper()?;
        }
        Ok(())
    }
    pub fn reap(&mut self) -> std::io::Result<()> {
        self.children
            .retain_mut(|c| matches!(c.try_wait(), Ok(None)));
        if let Some(child) = &mut self.wallpaper_child
            && let Some(status) = child.try_wait()?
        {
            self.wallpaper_child = None;
            if self.retried {
                return Err(std::io::Error::other(format!("exited with {status}")));
            }
            self.retried = true;
            self.start_wallpaper()?;
        }
        Ok(())
    }
}
impl Drop for Programs {
    fn drop(&mut self) {
        self.stop_wallpaper();
    }
}
