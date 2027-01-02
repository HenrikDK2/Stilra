use super::{Clock, Wake, timing};
use crate::input::keys::KeyEntryState;
use crate::{
    render::{
        frame_callbacks::overdue::FrameCallbacksOverdueState as _,
        views::frame::ViewsFrameState as _,
    },
    state::State,
    trace::Event,
};
use std::io;
use stilra_sys::event::{Poll, Timer};
use wm_kms_api::phase::Phase;

impl Clock {
    pub(in crate::backend) fn nodes(
        &mut self,
        poll: &Poll,
        state: &mut State,
        timer: &Timer,
    ) -> io::Result<()> {
        let Some(controls) = &mut self.controls else {
            return Ok(());
        };

        if !controls.watch.changed()? {
            return Ok(());
        }

        let pause = controls.directory.join("paused").exists();

        if pause && self.phase == Phase::Active {
            controls.remove(state);
            state.reset_input();
            self.phase.pause(
                self.callback_at.is_some()
                    || matches!(self.wake, Some(Wake::Fence | Wake::Complete { .. })),
            );

            if self.phase == Phase::Paused || matches!(self.wake, Some(Wake::Repaint(_))) {
                self.wake = None;
                timer.set_at(0)?;
            }

            if self.phase == Phase::Paused {
                note_pause(state);
            } else {
                eprintln!("fake KMS draining");
            }
        }

        if let Some(Wake::Complete { at, held, .. }) = &mut self.wake
            && *held
            && !controls.hold_flip()
        {
            timer.set_at(*at)?;
            *held = false;
        }

        if !pause && self.phase == Phase::Paused {
            self.resume(state);
        }

        if self.phase == Phase::Active
            && let Some(controls) = &mut self.controls
        {
            controls.reconcile(poll, state)?;
        }

        Ok(())
    }

    pub(super) fn resume(&mut self, state: &mut State) {
        self.phase = Phase::Active;
        state.display_returned();
        self.timing = timing::Timing::new(self.refresh_mhz);
        state.dirty.add(state.drawn_area());
        state
            .trace
            .push(Event::Number("kms-resume", state.clock.seq));
        eprintln!("fake KMS resumed");
    }
}

pub(super) fn note_pause(state: &mut State) {
    state.display_left();
    state
        .trace
        .push(Event::Number("kms-pause", state.clock.seq));
    eprintln!("fake KMS paused");
}
