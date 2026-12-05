//! Greeter frame state and wallpaper worker.

use super::{App, Result, Stage};
use std::{ops::ControlFlow, thread};
use stilra_app::lock_screen::{
    Identity,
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
    assets: Appearance,
    revision: u64,
    loading: bool,
}

#[derive(Default)]
pub(super) struct Appearance {
    wallpaper: Option<Wallpaper>,
    picture: Option<Vec<u32>>,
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
            Control::Answer | Control::Submit => self.selected_user().is_some(),
            Control::Suspend => self.suspend,
            _ => true,
        })
    }

    pub(super) fn load_wallpaper(&mut self) {
        self.background.revision += 1;
        self.background.assets = Appearance::default();
        self.screens.invalidate();
        self.start_wallpaper();
    }

    fn start_wallpaper(&mut self) {
        if self.background.loading {
            return;
        }

        let user = self.selected_user();
        let home = user.and_then(|user| user.home.clone());
        let name = user.map(|user| user.name.clone());
        let revision = self.background.revision;
        let mail = self.appearance.clone();
        self.background.loading = thread::Builder::new()
            .name("wallpaper".into())
            .spawn(move || {
                let assets = Appearance {
                    wallpaper: Wallpaper::load(home.as_deref()),
                    picture: name.as_deref().and_then(Identity::account_picture),
                };

                let _ = mail.send((revision, assets));
            })
            .is_ok();
    }

    pub(super) fn appearance_loaded(&mut self, revision: u64, assets: Appearance) {
        self.background.loading = false;

        if revision != self.background.revision {
            self.start_wallpaper();
        } else if assets.wallpaper.is_some() || assets.picture.is_some() {
            self.background.assets = assets;
            self.background.revision += 1;
            self.screens.invalidate();
        }
    }

    pub(super) fn answer(
        stage: Stage,
        secret: &stilra_ui::widgets::Secret,
        caps: bool,
    ) -> Answer<'_> {
        match stage {
            Stage::Prompt(Prompt::Visible) => Answer::Visible(secret),
            Stage::Choose | Stage::Prompt(Prompt::Secret) => Answer::Secret {
                dots: secret.len(),
                caps,
            },
            _ => Answer::Hidden,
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

        let mut enabled = [Control::Answer; Control::ALL.len()];
        let mut count = 0;

        for (control, slot) in self.enabled().zip(&mut enabled) {
            *slot = control;
            count += 1;
        }

        let user = self.other.as_ref().or_else(|| self.users.get(self.user));
        let view = View {
            time: &self.time,
            user: user.map_or("Sign in", |user| &user.label),
            session: &self.session_labels[self.session],
            sessions: &self.session_labels,
            menu: self.menu,
            accounts: self
                .picker
                .as_ref()
                .map(|picker| picker.view(&self.user_labels)),
            switch_user: self.stage == Stage::Choose,
            answer: if user.is_some() {
                Self::answer(self.stage, &self.secret, self.caps)
            } else {
                Answer::Hidden
            },
            picture: self.background.assets.picture.as_deref(),
            sleep: self.suspend,
            shake: 0,
            note: &self.note,
            failed: self.failed,
            focus: self.focus,
            enabled: &enabled[..count],
        };

        let painting = &mut self.painting;
        let backdrop = (
            self.background.revision,
            self.background.assets.wallpaper.as_ref(),
        );
        let painted = self
            .screens
            .paint_scaled(|_, screen, size, scale, memory| {
                screen.draw(Surface { size, scale }, memory, painting, &view, backdrop);
            })?;

        Ok(ControlFlow::Continue((self.deadline, painted > 0)))
    }
}
