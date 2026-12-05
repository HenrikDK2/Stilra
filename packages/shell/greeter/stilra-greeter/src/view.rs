//! Greeter frame state and wallpaper worker.

use super::{App, Result, Stage};
use std::{ops::ControlFlow, thread};
use stilra_app::lock_screen::{
    sign_in::{Answer, Control, Surface, View},
    wallpaper::Wallpaper,
};

use stilra_greetd::Prompt;
use stilra_time::LocalTime;

const CHOICES: &[Control] = &[
    Control::Answer,
    Control::Submit,
    Control::User,
    Control::Session,
    Control::Reboot,
    Control::PowerOff,
    Control::Suspend,
];

/// One worker at a time loads the latest selected account's backdrop.
#[derive(Default)]
pub(super) struct Background {
    wallpaper: Option<Wallpaper>,
    revision: u64,
    loading: bool,
}

impl App {
    pub(super) fn enabled(&self) -> impl Iterator<Item = Control> + '_ {
        let controls = match self.stage {
            Stage::Choose => CHOICES,
            Stage::Prompt(Prompt::Secret | Prompt::Visible) => &[Control::Answer, Control::Submit],
            Stage::Prompt(_) => &[Control::Submit][..],
            _ => &[],
        };

        controls.iter().copied().filter(|control| match control {
            Control::User => self.users.len() > 1,
            Control::Answer | Control::Submit => !self.users.is_empty(),
            Control::Suspend => self.suspend,
            _ => true,
        })
    }

    pub(super) fn load_wallpaper(&mut self) {
        self.background.revision += 1;
        self.background.wallpaper = None;
        self.screens.invalidate();
        self.start_wallpaper();
    }

    fn start_wallpaper(&mut self) {
        if self.background.loading {
            return;
        }

        let home = self.users.get(self.user).and_then(|user| user.home.clone());
        let revision = self.background.revision;
        let mail = self.appearance.clone();
        self.background.loading = thread::Builder::new()
            .name("wallpaper".into())
            .spawn(move || {
                let _ = mail.send((revision, Wallpaper::load(home.as_deref())));
            })
            .is_ok();
    }

    pub(super) fn wallpaper_loaded(&mut self, revision: u64, wallpaper: Option<Wallpaper>) {
        self.background.loading = false;

        if revision != self.background.revision {
            self.start_wallpaper();
        } else if wallpaper.is_some() {
            self.background.wallpaper = wallpaper;
            self.background.revision += 1;
            self.screens.invalidate();
        }
    }

    pub(super) fn frame(&mut self, now: u64) -> Result<ControlFlow<i32, (u64, bool)>> {
        if let Stage::Exit(status) = self.stage {
            return Ok(ControlFlow::Break(status));
        }

        if now >= self.deadline {
            self.time = LocalTime::now();
            self.deadline = now + (60 - u64::from(self.time.second)) * 1_000_000_000;
            self.screens.invalidate();
        }

        let answer = match self.stage {
            Stage::Prompt(Prompt::Visible) => Answer::Visible(&self.secret),
            Stage::Choose | Stage::Prompt(Prompt::Secret) => Answer::Secret {
                dots: self.secret.len(),
                caps: self.caps,
            },
            _ => Answer::Hidden,
        };

        let mut enabled = [Control::Answer; Control::ALL.len()];
        let mut count = 0;

        for (control, slot) in self.enabled().zip(&mut enabled) {
            *slot = control;
            count += 1;
        }

        let view = View {
            time: &self.time,
            user: self
                .users
                .get(self.user)
                .map_or("Sign in", |user| &user.label),
            session: &self.session_labels[self.session],
            sessions: &self.session_labels,
            menu: self.menu,
            switch_user: self.users.len() > 1,
            answer,
            note: &self.note,
            failed: self.failed,
            focus: self.focus,
            enabled: &enabled[..count],
        };

        let painting = &mut self.painting;
        let backdrop = (self.background.revision, self.background.wallpaper.as_ref());
        let painted = self
            .screens
            .paint_scaled(|_, screen, size, scale, memory| {
                screen.draw(Surface { size, scale }, memory, painting, &view, backdrop);
            })?;

        Ok(ControlFlow::Continue((self.deadline, painted > 0)))
    }
}
