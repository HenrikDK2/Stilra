//! Greeter frame state and wallpaper worker.

use super::{App, Result, Stage};
use std::{ops::ControlFlow, path::PathBuf, thread};
use stilra_lock_screen::{
    Identity,
    sign_in::{
        self, Account, AccountRow, Answer, Control, OTHER_USER, PointerPaint, Surface, View,
    },
    wallpaper::Wallpaper,
};

use stilra_greetd::Prompt;
use stilra_time::LocalTime;
use stilra_wlclient::OutputId;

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
    home: Option<Option<PathBuf>>,
    wallpaper: Option<Wallpaper>,
    wallpaper_revision: u64,
    portraits: Vec<(usize, Option<Vec<u32>>)>,
    manual_picture: Option<Vec<u32>>,
    revision: u64,
    loading: bool,
}

#[derive(Default)]
pub(super) struct Appearance {
    wallpaper: Option<(Option<PathBuf>, Option<Wallpaper>)>,
    portraits: Vec<(usize, Option<Vec<u32>>)>,
    manual_picture: Option<Vec<u32>>,
}

// Keep nearby portraits alive while the row is scrolling.
const PORTRAIT_RADIUS: usize = AccountRow::CAPACITY + 2;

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
        self.background.manual_picture = None;
        self.screens.invalidate();
        self.start_wallpaper();
    }

    fn start_wallpaper(&mut self) {
        if self.background.loading {
            return;
        }

        let selected = self.selected_user();
        let uid = selected.and_then(|user| user.uid);
        let home = selected.and_then(|user| user.home.as_ref());
        let change_wallpaper = self
            .background
            .home
            .as_ref()
            .is_none_or(|loaded| loaded.as_ref() != home);
        let home = home.cloned();
        let manual = self.other.as_ref().map(|user| user.name.clone());
        let portraits: Vec<_> = (self.user.saturating_sub(PORTRAIT_RADIUS)
            ..(self.user + PORTRAIT_RADIUS + 1).min(self.users.len()))
            .filter(|&index| {
                !self
                    .background
                    .portraits
                    .iter()
                    .any(|(loaded, _)| *loaded == index)
            })
            .map(|index| (index, self.users[index].name.clone()))
            .collect();

        if !change_wallpaper && manual.is_none() && portraits.is_empty() {
            return;
        }

        let revision = self.background.revision;
        let mail = self.appearance.clone();
        self.background.loading = thread::Builder::new()
            .name("wallpaper".into())
            .spawn(move || {
                let assets = Appearance {
                    wallpaper: change_wallpaper.then(|| {
                        let wallpaper = match (home.as_deref(), uid) {
                            (Some(path), Some(uid)) => Wallpaper::load_for_account(Some(path), uid),
                            _ => Wallpaper::load(None),
                        };
                        (home, wallpaper)
                    }),
                    manual_picture: manual.as_deref().and_then(Identity::account_picture),
                    portraits: portraits
                        .into_iter()
                        .map(|(index, name)| (index, Identity::account_picture(&name)))
                        .collect(),
                };

                let _ = mail.send((revision, assets));
            })
            .is_ok();
    }

    pub(super) fn appearance_loaded(&mut self, revision: u64, assets: Appearance) {
        self.background.loading = false;
        self.background.portraits.extend(assets.portraits);
        self.background
            .portraits
            .retain(|(index, _)| index.abs_diff(self.user) <= PORTRAIT_RADIUS);

        if revision != self.background.revision {
            self.start_wallpaper();
        } else {
            if let Some((home, wallpaper)) = assets.wallpaper {
                self.background.home = Some(home);
                self.background.wallpaper = wallpaper;
                self.background.wallpaper_revision += 1;
            }

            self.background.manual_picture = assets.manual_picture;
        }

        self.screens.invalidate();
    }

    pub(super) fn answer(
        stage: Stage,
        secret: &stilra_ui::TextEdit<stilra_app::text_field::Credential>,
        caps: bool,
    ) -> Answer<'_> {
        match stage {
            Stage::Prompt(Prompt::Visible) => Answer::Visible(secret),
            Stage::Choose | Stage::Prompt(Prompt::Secret) => Answer::Secret { edit: secret, caps },
            _ => Answer::Hidden,
        }
    }

    fn advance_caret(&mut self, monotonic_now_ns: u64, keyboard: Option<OutputId>) -> u64 {
        if self.field_output != keyboard {
            self.field_output = keyboard;
            self.screens.invalidate();
        }

        let answering = self.answer_focused();

        let (caret_deadline_monotonic_ns, damage) = if let Some(picker) = &mut self.picker {
            self.secret.stop_caret();
            stilra_app::text_field::advance(picker.field(), keyboard.is_some(), monotonic_now_ns)
        } else {
            stilra_app::text_field::advance(
                &mut self.secret,
                keyboard.is_some() && answering,
                monotonic_now_ns,
            )
        };

        if let (Some(output), Some(rect)) = (keyboard, damage) {
            self.screens.invalidate_rect(output, rect);
        }

        caret_deadline_monotonic_ns.unwrap_or(u64::MAX)
    }

    fn update_clock(&mut self, monotonic_now_ns: u64) {
        if monotonic_now_ns >= self.clock_deadline_monotonic_ns {
            self.time = LocalTime::now();
            let remaining_minute_ns = (60 - u64::from(self.time.second)) * 1_000_000_000;
            self.clock_deadline_monotonic_ns = monotonic_now_ns + remaining_minute_ns;
            self.screens.invalidate_regions(sign_in::clock_region);
        }
    }

    /// Advance the greeter on the runtime's monotonic clock, in nanoseconds.
    pub(super) fn frame(&mut self, now_ns: u64) -> Result<ControlFlow<i32, (u64, bool)>> {
        if let Stage::Exit(status) = self.stage {
            return Ok(ControlFlow::Break(status));
        }

        self.update_clock(now_ns);
        let frame = self.motion.frame(now_ns);
        self.refresh_sign_in_cursor();
        let pointer_moving = self.advance_pointer_feedback(now_ns, frame.changed);
        let paced = frame.moving || pointer_moving;

        let keyboard = self.seat.keyboard_focus();
        let caret_deadline_ns = self.advance_caret(now_ns, keyboard);
        let deadline_ns = self.clock_deadline_monotonic_ns.min(caret_deadline_ns);

        if !self.screens.needs_paint(paced) {
            return Ok(ControlFlow::Continue((deadline_ns, false)));
        }

        let painted = self.paint_sign_in(now_ns, frame.position, paced, keyboard)?;

        Ok(ControlFlow::Continue((deadline_ns, painted)))
    }

    fn paint_sign_in(
        &mut self,
        now_ns: u64,
        position: f32,
        paced: bool,
        keyboard: Option<OutputId>,
    ) -> Result<bool> {
        let (enabled, count) = self.paint_controls();
        let user = self.other.as_ref().or_else(|| self.users.get(self.user));
        let mut entries = [Account::default(); AccountRow::CAPACITY];
        let visible = AccountRow::visible(position, self.users.len());

        let row = if self.other.is_none() && !visible.is_empty() {
            for (index, entry) in visible.clone().zip(&mut entries) {
                *entry = Account {
                    name: &self.users[index].label,
                    picture: self
                        .background
                        .portraits
                        .iter()
                        .find_map(|(account, picture)| {
                            (*account == index).then_some(picture.as_deref()).flatten()
                        }),
                };
            }

            Some(AccountRow::new(
                position,
                self.users.len(),
                &entries[..visible.len()],
            ))
        } else {
            None
        };
        let [clock, date] = sign_in::reading(&self.time);
        let mut view = View {
            time: &clock,
            date: &date,
            user: user.map_or("Sign in", |user| &user.label),
            session: &self.session_labels[self.session],
            sessions: &self.session_labels,
            menu: self.menu,
            accounts: self
                .picker
                .as_ref()
                .map(|picker| picker.view(&self.user_labels)),
            row,
            account_control: (self.stage == Stage::Choose).then_some(
                if self.users.len() > AccountRow::CAPACITY {
                    "Switch user"
                } else {
                    OTHER_USER
                },
            ),
            answer: if user.is_some() {
                Self::answer(self.stage, &self.secret, self.caps)
            } else {
                Answer::Hidden
            },
            picture: self.background.manual_picture.as_deref(),
            sleep: self.suspend,
            shake: 0,
            note: &self.note,
            failed: self.failed,
            focus: self.focus,
            field_focused: false,
            enabled: &enabled[..count],
            pointer: None,
        };

        let painting = &mut self.painting;
        let revision = self.background.wallpaper_revision;
        let wallpaper = &mut self.background.wallpaper;
        let painted = self
            .screens
            .paint_rows(paced, |id, screen, size, scale, memory, rows| {
                view.field_focused = keyboard == Some(id);
                view.pointer = Some(PointerPaint::scoped(
                    &self.pointer.tint,
                    id,
                    if self.motion.enabled() {
                        now_ns
                    } else {
                        u64::MAX
                    },
                ));
                screen.draw_rows(
                    (Surface { size, scale }, rows),
                    memory,
                    painting,
                    &view,
                    (revision, wallpaper.as_mut()),
                );
            })?
            != 0;

        if painted && let Some(wallpaper) = wallpaper {
            wallpaper.compact();
        }

        Ok(painted)
    }

    fn advance_pointer_feedback(&mut self, monotonic_now_ns: u64, motion_changed: bool) -> bool {
        if motion_changed || self.pointer.moving {
            self.screens.invalidate();
        }

        self.pointer.moving =
            self.motion.enabled() && self.pointer.tint.moving(monotonic_now_ns, |_| true);

        self.pointer.moving
    }

    fn paint_controls(&self) -> ([Control; Control::ALL.len()], usize) {
        let mut enabled = [Control::Answer; Control::ALL.len()];
        let mut count = 0;

        for (control, slot) in self.enabled().zip(&mut enabled) {
            *slot = control;
            count += 1;
        }

        (enabled, count)
    }
}
