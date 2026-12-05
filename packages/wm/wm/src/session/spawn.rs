mod companion;
mod polkit;
mod portal;
use companion::Companion;
pub(crate) use portal::{PortalPeer, TOKEN as PORTAL_TOKEN};
use std::{
    ffi::{OsStr, OsString},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Stdio,
};

use stilra_desktop::{Children, Launch};
use stilra_sys::event::{Poll, Signals};
use wayland_server::DisplayHandle;

/// Session variables every child gets, overriding inherited values (`WAYLAND_DISPLAY` set apart).
pub(crate) const SESSION_ENV: [(&str, &str); 4] = [
    ("XDG_SESSION_TYPE", "wayland"),
    ("XDG_CURRENT_DESKTOP", "wm"),
    ("NIXOS_OZONE_WL", "1"),
    ("ELECTRON_OZONE_PLATFORM_HINT", "auto"),
];

fn is_executable(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Resolves a command word like the shell: paths as given, bare names through PATH.
fn executable(word: &str) -> Option<PathBuf> {
    if word.contains('/') {
        return Some(PathBuf::from(word));
    }

    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|dir| dir.join(word))
        .find(|path| is_executable(path))
}

/// Shortest time between two `bell` command starts, so a client cannot fork-bomb the session.
const BELL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(100);

pub struct Programs {
    terminal: Option<Launch>,
    launcher: Option<Launch>,
    /// The `bell` command; `None` when unset or its program is absent.
    bell: Option<Launch>,
    /// When the `bell` command last started; rings within `BELL_INTERVAL` are dropped.
    last_bell: Option<std::time::Instant>,
    /// Resolved `spawn` binding commands, indexed like `Keys::commands`; `None` when not found.
    spawns: Vec<Option<Launch>>,
    layout_indicators: Vec<Launch>,
    children: Children,
    socket: String,
    polkit: polkit::Agent,
    wallpaper: Companion,
    panel: Companion,
    lock: Companion,
    pub signals: Signals,
    display: Option<(String, PathBuf)>,
    portal: portal::Portal,
    /// `XDG_ACTIVATION_TOKEN` for the next process started.
    activation_token: Option<String>,
}

impl Programs {
    pub fn new(
        signals: Signals,
        terminal: String,
        launcher: String,
        socket: String,
        display: Option<(&str, &std::path::Path)>,
        scale: u32,
    ) -> std::io::Result<Self> {
        let mut programs = Self {
            terminal: None,
            launcher: None,
            bell: None,
            last_bell: None,
            spawns: Vec::new(),
            layout_indicators: Vec::new(),
            children: Children::default(),
            socket: socket.clone(),
            polkit: polkit::Agent::default(),
            wallpaper: Companion::new("wallpaper"),
            panel: Companion::new("panel"),
            lock: Companion::new("lock"),
            signals,
            display: display.map(|(name, auth)| (name.to_owned(), auth.to_owned())),
            portal: portal::Portal::new(scale)?,
            activation_token: None,
        };

        programs.configure(&terminal, &launcher, &socket);
        Ok(programs)
    }

    pub fn configure(&mut self, terminal: &str, launcher: &str, socket: &str) {
        self.terminal = self.resolve(terminal, socket);
        self.launcher = self.resolve(launcher, socket);
    }

    /// Resolves the `bell` command; `None` clears it.
    pub fn configure_bell(&mut self, command: Option<&str>) {
        self.bell = command.and_then(|spec| self.resolve(spec, &self.socket));
    }

    /// Starts the `bell` command; no-op without one.
    pub fn ring_bell(&mut self) -> std::io::Result<()> {
        let Some(launch) = self.bell.as_mut() else {
            return Ok(());
        };

        let now = std::time::Instant::now();

        if self
            .last_bell
            .is_some_and(|last| now.duration_since(last) < BELL_INTERVAL)
        {
            return Ok(());
        }

        self.last_bell = Some(now);

        self.children.spawn(launch).map(drop)
    }

    /// Resolves the command lines of `spawn` bindings, in `Keys::commands` order.
    pub fn configure_spawns(&mut self, commands: &[String], layouts: &[String]) {
        self.spawns = commands
            .iter()
            .map(|spec| self.resolve(spec, &self.socket))
            .collect();
        self.layout_indicators.clear();

        if let Some(Some(osd)) = self.spawns.get_mut(wm_core::keymap::POWER_COMMAND) {
            let executable = osd.command_mut().get_program().to_owned();
            self.layout_indicators = layouts
                .iter()
                .map(|name| self.command(&executable, ["layout", name], &self.socket))
                .collect();
        }
    }

    /// Builds the command for a configured command line, or `None` when its program is absent.
    fn resolve(&self, spec: &str, socket: &str) -> Option<Launch> {
        let words = wm_core::config::command_words(spec).ok()?;
        let mut args = words.iter();
        let exe = args.next()?;

        // Resolve once: an absent program must never incur a fork or PATH search on a shortcut.
        let executable = executable(exe)?;

        Some(self.command(executable.as_os_str(), args, socket))
    }

    fn command(
        &self,
        executable: &OsStr,
        args: impl IntoIterator<Item = impl AsRef<OsStr>>,
        socket: &str,
    ) -> Launch {
        let mut launch = self.session_command(executable, args, socket);
        launch.command_mut().stdout(Stdio::null());
        launch
    }

    /// A child with the session environment and default signals; stdout inherited.
    fn session_command(
        &self,
        executable: &OsStr,
        args: impl IntoIterator<Item = impl AsRef<OsStr>>,
        socket: &str,
    ) -> Launch {
        let mut launch = Launch::new(executable)
            .args(args)
            .envs(SESSION_ENV)
            .env("WAYLAND_DISPLAY", socket);

        launch = match &self.display {
            Some((display, auth)) => launch.env("DISPLAY", display).env("XAUTHORITY", auth),
            None => launch.env_remove("DISPLAY"),
        };

        self.signals.restore_in_child(launch.command_mut());
        launch
    }

    /// Give the next started process `token` in `XDG_ACTIVATION_TOKEN`.
    pub fn set_activation_token(&mut self, token: String) {
        self.activation_token = Some(token);
    }

    pub fn start(&mut self, words: &[String], socket: &str) -> std::io::Result<u32> {
        let mut launch = self.command(words[0].as_ref(), &words[1..], socket);
        pass_token(&mut self.activation_token, &mut launch);

        self.children.spawn(&mut launch)
    }

    /// Starts a helper program with the session environment, such as the idle lock.
    pub fn run_session(&mut self, words: &[&str]) -> std::io::Result<u32> {
        let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
        let socket = self.socket.clone();

        self.start(&words, &socket)
    }

    pub fn launch(&mut self, terminal: bool) -> std::io::Result<u32> {
        let launch = if terminal {
            &mut self.terminal
        } else {
            &mut self.launcher
        };

        let launch = launch.as_mut().ok_or(std::io::ErrorKind::NotFound)?;
        pass_token(&mut self.activation_token, launch);

        self.children.spawn(launch)
    }

    /// Starts the `spawn` command at `index` of `Keys::commands`.
    pub fn spawn(&mut self, index: usize) -> std::io::Result<u32> {
        let launch = self.spawns.get_mut(index).and_then(Option::as_mut);
        let launch = launch.ok_or(std::io::ErrorKind::NotFound)?;
        pass_token(&mut self.activation_token, launch);

        self.children.spawn(launch)
    }

    pub fn has_spawn(&self, index: usize) -> bool {
        self.spawns.get(index).is_some_and(Option::is_some)
    }

    /// Shows the layout using the command prepared when the config was applied.
    pub fn show_layout(&mut self, index: usize) {
        if let Some(launch) = self.layout_indicators.get_mut(index) {
            let _ = self.children.spawn(launch);
        }
    }

    pub fn wallpaper(
        &mut self,
        args: Option<Vec<String>>,
        path: Option<&std::path::Path>,
    ) -> std::io::Result<()> {
        self.wallpaper.configure(
            args.map(|words| {
                let mut args = Vec::new();

                if let Some(path) = path {
                    args.extend(["--config".into(), path.into()]);
                }

                args.extend(words.into_iter().map(OsString::from));
                args
            }),
            &self.socket,
            &self.signals,
        )
    }

    /// Runs the `lock --watch` service, which locks on logind requests; absent binary: off.
    pub fn lock_watch(&mut self, run: bool) -> std::io::Result<()> {
        if let Err(error) = self.polkit.configure(run, &self.socket, &self.signals) {
            stilra_log::warn!("app", "polkit agent launch failed: {error}");
        }

        self.lock.configure(
            run.then(|| vec!["--watch".into()]),
            &self.socket,
            &self.signals,
        )
    }

    pub fn lock_watcher_running(&self) -> bool {
        self.lock.running()
    }

    /// `None` stops the panel; `Some(path)` runs it, with `--config` when a file exists.
    pub fn panel(&mut self, run: Option<Option<&std::path::Path>>) -> std::io::Result<()> {
        self.panel.configure(
            run.map(|path| match path {
                Some(p) => vec!["--config".into(), p.into()],
                None => Vec::new(),
            }),
            &self.socket,
            &self.signals,
        )
    }

    /// Watches the respawn timer and starts the portal; a failed start only logs.
    pub fn boot_portal(
        &mut self,
        poll: &Poll,
        handle: &mut DisplayHandle,
        path: Option<&std::path::Path>,
    ) -> std::io::Result<()> {
        self.portal.config = path.map(std::path::Path::to_path_buf);
        self.portal.watch(poll)?;

        if let Err(e) = self.start_portal(handle) {
            stilra_log::warn!("app", "wm-portal start failed: {e}");
        }

        Ok(())
    }

    /// Spawns `wm-portal` now on a private connection; no-op without a portal command.
    pub fn start_portal(&mut self, handle: &mut DisplayHandle) -> std::io::Result<()> {
        let Some(words) = self.portal.words() else {
            return Ok(());
        };

        let launch = self.session_command(&words[0], &words[1..], &self.socket);

        self.portal.spawn(launch, handle)
    }

    /// Resets the respawn backoff; the portal sent `wm_share_v1.ready`.
    pub fn portal_ready(&mut self) {
        self.portal.ready();
    }

    /// Spawns the portal unless it runs or its respawn is pending.
    pub fn ensure_portal(&mut self, handle: &mut DisplayHandle) -> std::io::Result<()> {
        if self.portal.busy() {
            return Ok(());
        }

        self.start_portal(handle)
    }

    /// Whether a portal process runs (it may not have sent `ready` yet).
    pub fn portal_running(&self) -> bool {
        self.portal.running()
    }

    /// Respawns the portal when its backoff timer fires; failures log and retry on backoff.
    pub fn portal_fired(&mut self, handle: &mut DisplayHandle) {
        let result = self.portal.fired().and_then(|()| self.start_portal(handle));

        if let Err(e) = result {
            stilra_log::warn!("app", "wm-portal respawn failed: {e}");
        }
    }

    pub fn reap(&mut self) -> [(&'static str, std::io::Result<()>); 3] {
        self.polkit.reap();
        self.children.reap();

        [
            (
                "Wallpaper",
                self.wallpaper.reap(&self.socket, &self.signals),
            ),
            ("Panel", self.panel.reap(&self.socket, &self.signals)),
            ("Lock", self.lock.reap(&self.socket, &self.signals)),
        ]
    }
}

impl crate::state::State {
    pub fn reap_programs(&mut self) {
        for (name, result) in self.programs.reap() {
            match result {
                // The lock watcher is optional: a failure keeps its feature off without a banner.
                Err(e) if name == "Lock" => stilra_log::warn!("app", "lock watcher failed: {e}"),
                Err(e) => self.companion_error(name, e),
                Ok(()) => {}
            }
        }

        if let Err(e) = self.programs.portal.reap() {
            stilra_log::warn!("app", "wm-portal reap failed: {e}");
        }
    }
}

/// Hand the pending activation token to `launch`; without one the child gets none.
fn pass_token(token: &mut Option<String>, launch: &mut Launch) {
    let command = launch.command_mut();

    match token.take() {
        Some(token) => command.env("XDG_ACTIVATION_TOKEN", token),
        None => command.env_remove("XDG_ACTIVATION_TOKEN"),
    };
}
