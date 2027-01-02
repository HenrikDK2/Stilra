//! Shortcut launches and the short-lived banner telling the user a program was not found.

use crate::handlers::desktop::panel::launch::launch_started;
use std::io;
use wm_capture_ops::share::actions::ShareActions as _;
use wm_ops_base::session::notice::SessionNoticeState as _;
use wm_state::State;

pub trait ConfigNoticeStateApi {
    fn launch_program(&mut self, terminal: bool);

    fn spawn_command(&mut self, index: usize);
}

impl ConfigNoticeStateApi for State {
    fn launch_program(&mut self, terminal: bool) {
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
                let words = wm_settings::config::command_words(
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

    fn spawn_command(&mut self, index: usize) {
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
                let words = wm_settings::config::command_words(spec).unwrap_or_default();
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
}

pub trait ConfigNoticeStateLocal {
    fn scoped_program(&mut self, pid: u32, app_id: &str, token: Option<&str>);
}

impl ConfigNoticeStateLocal for State {
    fn scoped_program(&mut self, pid: u32, app_id: &str, token: Option<&str>) {
        self.trace
            .push(wm_trace_model::Event::Number("spawn", pid.into()));

        if let Some(token) = token {
            launch_started(self, app_id, token, None);
        }

        self.share_scope_request(pid, app_id);
    }
}
