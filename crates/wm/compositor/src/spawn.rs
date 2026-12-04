mod companion;
use companion::Companion;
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
    /// Resolved `spawn` binding commands, indexed like `Keys::commands`; `None` when not found.
    spawns: Vec<Option<Command>>,
    children: Vec<Child>,
    socket: String,
    wallpaper: Companion,
    panel: Companion,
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
            spawns: Vec::new(),
            children: Vec::new(),
            socket: socket.clone(),
            wallpaper: Companion::new("wallpaper"),
            panel: Companion::new("panel"),
            signals,
            display: display.map(|(name, auth)| (name.to_owned(), auth.to_owned())),
        };

        programs.configure(&terminal, &launcher, &socket);
        programs
    }

    pub fn configure(&mut self, terminal: &str, launcher: &str, socket: &str) {
        self.terminal = self.resolve(terminal, socket);
        self.launcher = self.resolve(launcher, socket);
    }

    /// Resolves the command lines of `spawn` bindings, in `Keys::commands` order.
    pub fn configure_spawns(&mut self, commands: &[String]) {
        self.spawns = commands
            .iter()
            .map(|spec| self.resolve(spec, &self.socket))
            .collect();
    }

    /// Builds the command for a configured command line, or `None` when its program is absent.
    fn resolve(&self, spec: &str, socket: &str) -> Option<Command> {
        let words = wm_core::config::command_words(spec).ok()?;
        let mut args = words.iter();
        let exe = args.next()?;

        // Resolve once: an absent program must never incur a fork or PATH search on a shortcut.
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

        Some(self.command(executable.as_os_str(), args, socket))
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

    /// Starts the `spawn` command at `index` of `Keys::commands`.
    pub fn spawn(&mut self, index: usize) -> std::io::Result<u32> {
        let command = self.spawns.get_mut(index).and_then(Option::as_mut);
        let child = command.ok_or(std::io::ErrorKind::NotFound)?.spawn()?;
        let pid = child.id();
        self.children.push(child);

        Ok(pid)
    }

    pub fn wallpaper(&mut self, args: Option<Vec<String>>) -> std::io::Result<()> {
        self.wallpaper.configure(
            args.map(|words| words.into_iter().map(Into::into).collect()),
            &self.socket,
            &self.signals,
        )
    }

    pub fn panel(&mut self, path: Option<&std::path::Path>) -> std::io::Result<()> {
        self.panel.configure(
            path.map(|p| vec!["--config".into(), p.into()]),
            &self.socket,
            &self.signals,
        )
    }

    pub fn reap(&mut self) -> [(&'static str, std::io::Result<()>); 2] {
        self.children
            .retain_mut(|c| matches!(c.try_wait(), Ok(None)));
        [
            (
                "Wallpaper",
                self.wallpaper.reap(&self.socket, &self.signals),
            ),
            ("Panel", self.panel.reap(&self.socket, &self.signals)),
        ]
    }
}

impl crate::state::State {
    pub fn reap_programs(&mut self) {
        for (name, result) in self.programs.reap() {
            if let Err(e) = result {
                self.companion_error(name, e);
            }
        }
    }
}
