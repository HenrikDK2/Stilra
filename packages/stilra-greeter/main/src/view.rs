//! Greeter frame state and wallpaper worker.

mod backdrop;

pub(super) use backdrop::{Appearance, Background};

use super::{App, Result, Stage};
use std::ops::ControlFlow;
use stilra_lock_screen::{
    motion::{FRAME_NS, Levels, PACED_FALLBACK_NS},
    sign_in::{self, Answer, Control},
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

/// The longest wait for the final frame to reach the screen before exiting anyway.
const SHOWN_WAIT_NS: u64 = 250_000_000;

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
            self.screens.invalidate_content();
        }

        let answering = self.answer_focused();

        let (caret_deadline_monotonic_ns, damage) = if let Some(picker) = &mut self.accounts.picker
        {
            self.secret.stop_caret();
            stilra_app::text_field::advance(picker.field(), keyboard.is_some(), monotonic_now_ns)
        } else {
            stilra_app::text_field::advance(
                &mut self.secret,
                keyboard.is_some() && answering,
                monotonic_now_ns,
            )
        };

        if let Some(rect) = damage {
            self.screens.invalidate_rect(rect);
        }

        caret_deadline_monotonic_ns.unwrap_or(u64::MAX)
    }

    fn update_clock(&mut self, monotonic_now_ns: u64) {
        if monotonic_now_ns >= self.clock_deadline_monotonic_ns {
            self.time = LocalTime::now();
            let remaining_minute_ns = (60 - u64::from(self.time.second)) * 1_000_000_000;
            self.clock_deadline_monotonic_ns = monotonic_now_ns + remaining_minute_ns;
            self.screens.invalidate_region(sign_in::clock_region);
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

        let read_ns = self.finish_reading(now_ns);
        self.update_clock(now_ns);
        let frame = self.accounts.motion.frame(now_ns);
        let typed = self.secret.value().chars().count();
        let sample = self.feel.sample(now_ns, typed);

        let (fading, faded) = self.background.advance(now_ns);

        // Every monitor's backdrop fades in and sharpens on exit. After the fade: one more
        // paint at full wallpaper, then nothing.
        let sharpen = self.background.expect_exit(self.stage.leaving_soon());

        if fading || faded || sharpen || sample.frame.levels.leaving {
            self.screens.invalidate();
        } else if sample.moving || sample.frame.repaint {
            self.screens.invalidate_content();
        }

        self.refresh_sign_in_cursor();
        let pointer_moving = self.advance_pointer_feedback(now_ns, frame.changed);
        let paced = frame.moving || pointer_moving || sample.moving || fading;

        // Whichever monitor's surface has the keyboard: the content takes what is typed.
        let keyboard = self.seat.keyboard_focus();
        let caret_deadline_ns = self.advance_caret(now_ns, keyboard);
        let mut deadline_ns = self
            .clock_deadline_monotonic_ns
            .min(caret_deadline_ns)
            .min(read_ns);
        let animating = sample.moving || fading;

        self.check_handoff();
        if !self.screens.needs_paint(paced) {
            deadline_ns = deadline_ns.min(animation_deadline(
                now_ns,
                animating,
                self.screens.presented(),
            ));
            return Ok(ControlFlow::Continue((deadline_ns, false)));
        }

        self.follow_monitors();
        let painted =
            self.paint_sign_in(now_ns, (frame.position, paced), keyboard.is_some(), &sample)?;

        // Start the entrance once content is on screen, then draw its first moving frame.
        let started = painted && self.sign_in.visible() && self.feel.begin(now_ns);
        if started {
            self.screens.invalidate_content();
        }

        deadline_ns = deadline_ns.min(animation_deadline(
            now_ns,
            animating || started,
            self.screens.presented(),
        ));

        Ok(ControlFlow::Continue((deadline_ns, painted)))
    }

    fn finish_frame(&mut self, now_ns: u64, left: bool) -> Result<ControlFlow<i32, (u64, bool)>> {
        let frame = self.accounts.motion.frame(now_ns);
        let typed = self.secret.value().chars().count();
        let mut sample = self.feel.sample(now_ns, typed);
        sample.frame.levels = Levels {
            leaving: true,
            ..Levels::HIDDEN
        };

        let mut stage = self.stage;
        let flow = step_finishing(
            &mut stage,
            (left, now_ns),
            self,
            |app| app.screens.invalidate(),
            |app| {
                if app.screens.needs_paint(true) {
                    app.paint_sign_in(now_ns, (frame.position, true), false, &sample)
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
            self.screens.invalidate_content();
        }

        self.pointer.moving =
            self.accounts.motion.enabled() && self.pointer.tint.moving(monotonic_now_ns, |_| true);

        self.pointer.moving
    }
}

fn step_finishing<C>(
    stage: &mut Stage,
    (left, now_ns): (bool, u64),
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

fn animation_deadline(now_ns: u64, animating: bool, presented: bool) -> u64 {
    if !animating {
        return u64::MAX;
    }

    now_ns
        + if presented {
            FRAME_NS
        } else {
            PACED_FALLBACK_NS
        }
}

#[cfg(test)]
mod tests;
