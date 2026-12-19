//! Greeter frame state and wallpaper worker.

use super::{App, Result, Stage};
use std::{ops::ControlFlow, path::PathBuf, thread};
use stilra_lock_screen::{
    Identity,
    motion::{FRAME_NS, Levels},
    sign_in::{self, AccountRow, Answer, Control},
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
    pub(super) wallpaper: Option<Wallpaper>,
    pub(super) wallpaper_revision: u64,
    pub(super) portraits: Vec<(usize, Option<Vec<u32>>)>,
    pub(super) manual_picture: Option<Vec<u32>>,
    revision: u64,
    loading: bool,
    /// The wallpaper replacing the gradient after the first paint.
    pub(super) fade: Option<stilra_app::motion::Transition>,
    /// A frame has been painted, so a late wallpaper crossfades instead of popping.
    shown: bool,
}

#[derive(Default)]
pub(super) struct Appearance {
    wallpaper: Option<(Option<PathBuf>, Option<Wallpaper>)>,
    portraits: Vec<(usize, Option<Vec<u32>>)>,
    manual_picture: Option<Vec<u32>>,
}

/// The gradient hands over to a wallpaper that arrives after the first frame.
/// The longest wait for the final frame to reach the screen before exiting anyway.
const SHOWN_WAIT_NS: u64 = 250_000_000;
const BACKDROP_FADE: std::time::Duration = std::time::Duration::from_millis(250);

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
                if self.background.shown
                    && self.background.wallpaper.is_none()
                    && wallpaper.is_some()
                {
                    let ns = stilra_app::animations::duration(BACKDROP_FADE);
                    self.background.fade = (ns > 0).then(|| {
                        stilra_app::motion::Transition::new(stilra_wlclient::monotonic_ns(), ns)
                    });
                }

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

        if let Stage::Shown(at) = self.stage {
            let presented = self.screens.presented();
            if presented || now_ns.saturating_sub(at) >= SHOWN_WAIT_NS {
                // Only a presented final frame is known: the timeout's may still show content.
                if presented {
                    self.ending = stilra_login::greeter::Ending::Shown;
                }
                self.stage = Stage::Exit(0);
                return Ok(ControlFlow::Break(0));
            }

            return Ok(ControlFlow::Continue((at + SHOWN_WAIT_NS, false)));
        }

        // The exit has run: invalidate once, then wait for every output to paint its final
        // sharp frame without re-invalidating outputs that already painted.
        let left = self.stage == Stage::Leaving && self.feel.left(now_ns);
        if left || matches!(self.stage, Stage::Finishing(_)) {
            return self.finish_frame(now_ns, left);
        }

        self.update_clock(now_ns);
        let frame = self.motion.frame(now_ns);
        let typed = self.secret.value().chars().count();
        let sample = self.feel.sample(now_ns, typed);

        let mut fading = false;

        if let Some(fade) = self.background.fade {
            if fade.active(now_ns) {
                fading = true;
            } else {
                // One more paint at full wallpaper, then nothing.
                self.background.fade = None;
                self.screens.invalidate();
            }
        }

        if sample.moving || sample.frame.repaint || fading {
            self.screens.invalidate();
        }

        self.refresh_sign_in_cursor();
        let pointer_moving = self.advance_pointer_feedback(now_ns, frame.changed);
        let paced = frame.moving || pointer_moving || sample.moving || fading;

        let keyboard = self.seat.keyboard_focus();
        let caret_deadline_ns = self.advance_caret(now_ns, keyboard);
        let mut deadline_ns = self.clock_deadline_monotonic_ns.min(caret_deadline_ns);

        if sample.moving || fading {
            deadline_ns = deadline_ns.min(now_ns + FRAME_NS);
        }

        if !self.screens.needs_paint(paced) {
            return Ok(ControlFlow::Continue((deadline_ns, false)));
        }

        let painted = self.paint_sign_in(now_ns, (frame.position, paced), keyboard, &sample)?;

        self.background.shown |= painted;

        // Start the entrance once content is on screen, then draw its first moving frame.
        if painted && self.feel.begin(now_ns) {
            self.screens.invalidate();
            deadline_ns = deadline_ns.min(now_ns + FRAME_NS);
        }

        Ok(ControlFlow::Continue((deadline_ns, painted)))
    }

    fn finish_frame(&mut self, now_ns: u64, left: bool) -> Result<ControlFlow<i32, (u64, bool)>> {
        let frame = self.motion.frame(now_ns);
        let typed = self.secret.value().chars().count();
        let mut sample = self.feel.sample(now_ns, typed);
        sample.frame.levels = Levels {
            leaving: true,
            ..Levels::HIDDEN
        };

        let mut stage = self.stage;
        let flow = step_finishing(
            &mut stage,
            left,
            now_ns,
            self,
            |app| app.screens.invalidate(),
            |app| {
                if app.screens.needs_paint(true) {
                    app.paint_sign_in(now_ns, (frame.position, true), None, &sample)
                } else {
                    Ok(false)
                }
            },
            |app| app.screens.needs_paint(false),
        )?;
        self.stage = stage;
        Ok(flow)
    }

    fn advance_pointer_feedback(&mut self, monotonic_now_ns: u64, motion_changed: bool) -> bool {
        if motion_changed || self.pointer.moving {
            self.screens.invalidate();
        }

        self.pointer.moving =
            self.motion.enabled() && self.pointer.tint.moving(monotonic_now_ns, |_| true);

        self.pointer.moving
    }
}

fn step_finishing<C>(
    stage: &mut Stage,
    left: bool,
    now_ns: u64,
    ctx: &mut C,
    invalidate: impl FnOnce(&mut C),
    mut paint_ready: impl FnMut(&mut C) -> Result<bool>,
    any_dirty: impl Fn(&C) -> bool,
) -> Result<ControlFlow<i32, (u64, bool)>> {
    if *stage == Stage::Leaving && left {
        *stage = Stage::Finishing(now_ns);
        invalidate(ctx);
    }

    let Stage::Finishing(started_ns) = *stage else {
        unreachable!("step_finishing called outside Leaving/Finishing");
    };

    let painted = paint_ready(ctx)?;

    if !any_dirty(ctx) {
        *stage = Stage::Shown(now_ns);
        return Ok(ControlFlow::Continue((now_ns + SHOWN_WAIT_NS, painted)));
    }

    if now_ns.saturating_sub(started_ns) >= SHOWN_WAIT_NS {
        *stage = Stage::Exit(0);
        return Ok(ControlFlow::Break(0));
    }

    Ok(ControlFlow::Continue((started_ns + SHOWN_WAIT_NS, painted)))
}

#[cfg(test)]
mod tests;
