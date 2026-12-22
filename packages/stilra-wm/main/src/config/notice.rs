//! Shortcut launches and the short-lived banner telling the user a program was not found.

use crate::state::State;
use std::io;
use std::path::Path;

pub struct Notice {
    pub duration_ns: u64,
    pub(crate) timer: stilra_sys::event::Timer,
    programs: [String; 2],
    pub(crate) path: String,
    pub(crate) previous: Option<Option<crate::overlay::Banner>>,
}

impl Notice {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            duration_ns: 3_000_000_000,
            timer: stilra_sys::event::Timer::new()?,
            programs: Default::default(),
            path: String::new(),
            previous: None,
        })
    }

    pub fn watch(
        &self,
        poll: &stilra_sys::event::Poll,
        config: Option<&stilra_config::WatchedConfig>,
    ) -> io::Result<()> {
        self.timer.watch(poll, 10)?;

        if let Some(w) = config {
            w.register(poll, 8)?;
        }

        Ok(())
    }

    pub fn configure(&mut self, terminal: String, launcher: String, path: Option<&Path>) {
        self.programs = [launcher, terminal];
        self.path = path.map_or_else(
            || "$XDG_CONFIG_HOME/stilra/config".into(),
            |p| p.display().to_string(),
        );
    }
}

impl State {
    pub fn launch_program(&mut self, terminal: bool) {
        if !terminal && self.overlays.notice.programs[0].is_empty() {
            return;
        }

        self.pass_activation_token();

        match self
            .session
            .programs
            .launch(terminal, self.render.anim.shell_motion_speed())
        {
            Ok(app) => {
                let token = if terminal { app.token.as_deref() } else { None };
                self.scoped_program(app.pid, &app.app_id, token);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let setting = if terminal { "terminal" } else { "launcher" };
                let words = wm_core::config::command_words(
                    &self.overlays.notice.programs[usize::from(terminal)],
                )
                .unwrap_or_default();
                let program = words.first().map_or("", String::as_str);
                let message = format!(
                    "'{program}' was not found. Set {setting} = <program> in {}.",
                    self.overlays.notice.path
                );
                self.show_notice(&message);
            }
            Err(e) => stilra_log::warn!("config", "launch: {e}"),
        }
    }

    pub fn spawn_command(&mut self, index: usize) {
        self.pass_activation_token();

        match self.session.programs.spawn(index) {
            Ok(app) => self.scoped_program(app.pid, &app.app_id, app.token.as_deref()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let spec = self
                    .seat
                    .keys
                    .commands
                    .get(index)
                    .map_or("", String::as_str);
                let words = wm_core::config::command_words(spec).unwrap_or_default();
                let program = words.first().map_or("", String::as_str);
                let message = format!(
                    "'{program}' was not found. Install it or change its spawn binding in {}.",
                    self.overlays.notice.path
                );
                self.show_notice(&message);
            }
            Err(e) => stilra_log::warn!("config", "spawn: {e}"),
        }
    }

    pub fn show_notice(&mut self, message: &str) {
        stilra_log::warn!("config", "{message}");
        self.show_banner(message);
    }

    fn scoped_program(&mut self, pid: u32, app_id: &str, token: Option<&str>) {
        self.trace
            .push(crate::trace::Event::Number("spawn", pid.into()));

        if let Some(token) = token {
            self.launch_started(app_id, token, None);
        }

        self.share_scope_request(pid, app_id);
    }

    pub(crate) fn show_banner(&mut self, message: &str) {
        if let Err(e) = self
            .overlays
            .notice
            .timer
            .set(self.overlays.notice.duration_ns.max(1))
        {
            stilra_log::warn!("config", "shortcut notice timer: {e}");
            return;
        }

        let banner = crate::overlay::Banner::message(self.w, self.h, message, &self.style.theme);
        self.dirty.add(banner.rect);
        let old = self.overlays.banner.replace(banner);

        if let Some(b) = &old {
            self.dirty.add(b.rect);
        }

        self.overlays.notice.previous.get_or_insert(old);
    }

    pub fn expire_notice(&mut self) -> io::Result<()> {
        if !self.overlays.notice.timer.expired()? {
            return Ok(());
        }

        if let Some(previous) = self.overlays.notice.previous.take() {
            if let Some(b) = self.overlays.banner.take() {
                self.dirty.add(b.rect);
            }

            if let Some(b) = &previous {
                self.dirty.add(b.rect);
            }

            self.overlays.banner = previous;
            stilra_log::info!("config", "shortcut notice expired");
        }

        Ok(())
    }
}
