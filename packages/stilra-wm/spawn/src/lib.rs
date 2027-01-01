//! The programs a session runs: resolving, starting, respawning and reaping the terminal,
//! launcher, `spawn` bindings, bell, layout indicators, companions, polkit agent,
//! `wm-portal` and screenshot tool, with their environment and activation tokens.
//! `wm-session` re-exports this crate as `spawn`.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

mod activation;
mod companion;
mod polkit;
mod portal;
mod screenshot;
mod sibling;
use activation::pass_token;
use companion::Companion;
pub use portal::TOKEN as PORTAL_TOKEN;
use sibling::sibling_path;
use std::{
    ffi::{OsStr, OsString},
    path::PathBuf,
};

use stilra_desktop_entries::{Children, Launch};
use stilra_desktop_launch::{ExecutableSearch, executable, is_executable};
use stilra_sys::event::Signals;

/// Session variables every child gets, overriding inherited values (`WAYLAND_DISPLAY` set apart).
pub const SESSION_ENV: [(&str, &str); 5] = [
    stilra_log::SESSION_MARKER,
    ("XDG_SESSION_TYPE", "wayland"),
    ("XDG_CURRENT_DESKTOP", "wm"),
    ("NIXOS_OZONE_WL", "1"),
    ("ELECTRON_OZONE_PLATFORM_HINT", "auto"),
];

/// Shortest time between two `bell` command starts, so a client cannot fork-bomb the session.
const BELL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(100);

pub struct StartedProgram {
    pub pid: u32,
    pub app_id: String,
    pub token: Option<String>,
}

fn start_tokened(
    children: &mut Children,
    token: &mut Option<String>,
    launch: &mut Launch,
) -> std::io::Result<StartedProgram> {
    let token = pass_token(token, launch);
    let pid = children.spawn(launch)?;
    let app_id = launch.id().into();
    Ok(StartedProgram { pid, app_id, token })
}

/// Kills and reaps `child`; a failure may leave a zombie, so it is logged.
fn kill_and_reap(mut child: std::process::Child) {
    if let Err(error) = child.kill().and_then(|()| child.wait().map(drop)) {
        stilra_log::warn!("app", "child not reaped: {error}");
    }
}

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
    notifications: Companion,
    lock: Companion,
    pub signals: Signals,
    display: Option<(String, PathBuf)>,
    portal: portal::Portal,
    screenshot: screenshot::Screenshot,
    /// `XDG_ACTIVATION_TOKEN` for the next process started.
    activation_token: Option<String>,
}

impl Programs {
    #[expect(
        clippy::too_many_arguments,
        reason = "one constructor for the session identity and the portal marker"
    )]
    pub fn new(
        signals: Signals,
        terminal: String,
        launcher: String,
        socket: String,
        display: Option<(&str, &std::path::Path)>,
        scale: u32,
        portal_peer: std::sync::Arc<dyn wayland_server::backend::ClientData>,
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
            wallpaper: Companion::new("stilra-wallpaper"),
            panel: Companion::new("stilra-panel"),
            notifications: Companion::new("stilra-notify").stay_down_on_success(),
            lock: Companion::new("stilra-lock"),
            signals,
            display: display.map(|(name, auth)| (name.to_owned(), auth.to_owned())),
            portal: portal::Portal::new(scale, portal_peer)?,
            screenshot: screenshot::Screenshot::new(),
            activation_token: None,
        };

        programs.configure(&terminal, &launcher, &socket);
        Ok(programs)
    }

    fn configure(&mut self, terminal: &str, launcher: &str, socket: &str) {
        self.terminal = self.resolve(terminal, socket, executable);
        self.launcher = self.resolve(launcher, socket, executable);
    }

    /// Resolves the `bell` command; `None` clears it.
    pub fn configure_bell(&mut self, command: Option<&str>) {
        self.bell = command.and_then(|spec| self.resolve(spec, &self.socket, executable));
    }

    /// Resolves commands from one reload with a shared search, then installs their launches.
    pub fn configure_reload(
        &mut self,
        terminal: &str,
        launcher: &str,
        config: &wm_settings::config::Config,
        search: &mut ExecutableSearch,
    ) {
        self.terminal = self.resolve(terminal, &self.socket, |word| search.find(word));
        self.launcher = self.resolve(launcher, &self.socket, |word| search.find(word));
        self.configure_spawns_with(&config.keys.commands, &config.keyboard_layouts, search);
        self.bell = config
            .bell
            .as_deref()
            .and_then(|spec| self.resolve(spec, &self.socket, |word| search.find(word)));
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
        self.configure_spawns_with(commands, layouts, &mut ExecutableSearch::default());
    }

    fn configure_spawns_with(
        &mut self,
        commands: &[String],
        layouts: &[String],
        search: &mut ExecutableSearch,
    ) {
        self.spawns = commands
            .iter()
            .map(|spec| self.resolve(spec, &self.socket, |word| search.find(word)))
            .collect();
        self.layout_indicators.clear();

        if let Some(Some(osd)) = self.spawns.get_mut(wm_core_api::keymap::POWER_COMMAND) {
            let executable = osd.command_mut().get_program().to_owned();
            self.layout_indicators = layouts
                .iter()
                .map(|name| self.session_command(&executable, ["layout", name], &self.socket))
                .collect();
        }
    }

    /// Builds the command for a configured command line, or `None` when its program is absent.
    fn resolve(
        &self,
        spec: &str,
        socket: &str,
        executable: impl FnOnce(&str) -> Option<PathBuf>,
    ) -> Option<Launch> {
        let words = wm_settings::config::command_words(spec).ok()?;
        let mut args = words.iter();
        let exe = args.next()?;

        // Resolve once: an absent program must never incur a fork or PATH search on a shortcut.
        let executable = executable(exe)?;

        Some(self.session_command(executable.as_os_str(), args, socket))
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

    pub fn start(
        &mut self,
        words: &[String],
        socket: &str,
        app_id: Option<&str>,
    ) -> std::io::Result<u32> {
        let mut launch = self.session_command(words[0].as_ref(), &words[1..], socket);

        if let Some(id) = app_id {
            launch = launch.app_id(id);
        }

        pass_token(&mut self.activation_token, &mut launch);

        self.children.spawn(&mut launch)
    }

    /// Starts a helper program with the session environment, such as the idle lock.
    pub fn run_session(&mut self, words: &[&str]) -> std::io::Result<u32> {
        let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
        let socket = self.socket.clone();

        self.start(&words, &socket, None)
    }

    /// Starts a program shipped beside the compositor binary, falling back to `PATH`.
    pub fn run_sibling(&mut self, name: &str) -> std::io::Result<u32> {
        let program = std::env::current_exe()
            .ok()
            .and_then(|exe| sibling_path(&exe, name, is_executable))
            .map_or_else(
                || name.to_owned(),
                |path| path.to_string_lossy().into_owned(),
            );

        self.run_session(&[&program])
    }

    pub fn launch(&mut self, terminal: bool, motion_speed: f32) -> std::io::Result<StartedProgram> {
        let launch = if terminal {
            &mut self.terminal
        } else {
            &mut self.launcher
        };

        let launch = launch.as_mut().ok_or(std::io::ErrorKind::NotFound)?;

        if !terminal && launch.id() == "stilra-seek" {
            launch
                .command_mut()
                .env("STILRA_MOTION_SPEED", motion_speed.to_string());
        }

        start_tokened(&mut self.children, &mut self.activation_token, launch)
    }

    /// Starts the `spawn` command at `index` of `Keys::commands`.
    pub fn spawn(&mut self, index: usize) -> std::io::Result<StartedProgram> {
        let launch = self.spawns.get_mut(index).and_then(Option::as_mut);
        let launch = launch.ok_or(std::io::ErrorKind::NotFound)?;
        start_tokened(&mut self.children, &mut self.activation_token, launch)
    }

    pub fn has_spawn(&self, index: usize) -> bool {
        self.spawns.get(index).is_some_and(Option::is_some)
    }

    /// Shows the layout using the command prepared when the config was applied.
    pub fn show_layout(&mut self, index: usize) {
        if let Some(launch) = self.layout_indicators.get_mut(index)
            && let Err(error) = self.children.spawn(launch)
        {
            stilra_log::warn!("app", "layout indicator failed to start: {error}");
        }
    }

    /// Whether the desktop is to have the wallpaper program.
    pub fn wallpaper_wanted(&self) -> bool {
        self.wallpaper.wanted()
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
            stilra_log::warn!("app", "credential agent launch failed: {error}");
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

    pub fn reap(&mut self) -> [(&'static str, std::io::Result<()>); 4] {
        self.polkit.reap(&self.socket, &self.signals);
        self.children.reap();

        [
            (
                "Wallpaper",
                self.wallpaper.reap(&self.socket, &self.signals),
            ),
            ("Panel", self.panel.reap(&self.socket, &self.signals)),
            (
                "Notifications",
                self.notifications.reap(&self.socket, &self.signals),
            ),
            ("Lock", self.lock.reap(&self.socket, &self.signals)),
        ]
    }
}
