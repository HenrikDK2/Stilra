use super::{Clock, note_pause, timing};
use crate::state::State;
use std::io;
use stilra_sys::time::monotonic_ns;
use stilra_sys_display::drm::FlipEvent;

impl Clock {
    pub(super) fn waiting_callback_vblank(&self, state: &State, enabled: bool) -> bool {
        self.callback_at.is_some()
            && (state.dirty.is_empty()
                || enabled != self.enabled
                || super::super::pacing::may_tear(state, enabled, super::super::FlipMode::Vsync))
    }

    pub(super) fn arm_callback_vblank(&mut self, state: &mut State) -> io::Result<()> {
        let at = self.timing.next_vblank(monotonic_ns());
        self.callback_timer.as_ref().unwrap().set_at(at)?;
        self.callback_at = Some(at);
        timing::submit_callback_vblank(state);

        Ok(())
    }

    pub(in crate::backend) fn callback_vblank(&mut self, state: &mut State) -> io::Result<()> {
        let Some(at) = self.callback_at else {
            return Ok(());
        };

        match self.callback_timer.as_ref().unwrap().consume_shared() {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
            Err(error) => return Err(error),
        }

        self.callback_at = None;
        let event = self.event(state.clock.seq, at, false);
        self.timing.observe_callback(timing::timestamp(&event));
        timing::complete_callback_vblank(state, &event);

        self.finish_drain(state)
    }

    pub(super) fn cancel_callback_vblank(&mut self, state: &mut State) -> io::Result<()> {
        if self.callback_at.take().is_some() {
            self.callback_timer.as_ref().unwrap().set_at(0)?;
            timing::cancel_callback_vblank(state);
        }

        Ok(())
    }

    pub(super) fn event(&mut self, sequence: u64, at: u64, flip: bool) -> FlipEvent {
        if self.last_vblank.is_none_or(|last| at > last) {
            self.sequence = self.sequence.wrapping_add(1);
            self.last_vblank = Some(at);
        }

        FlipEvent {
            page_flip: flip,
            user_data: sequence,
            seconds: (at / 1_000_000_000) as u32,
            microseconds: ((at / 1000) % 1_000_000) as u32,
            sequence: self.sequence,
            crtc: 1,
        }
    }

    pub(super) fn finish_drain(&mut self, state: &mut State) -> io::Result<()> {
        if self.callback_at.is_some() || self.wake.is_some() || !self.phase.drained() {
            return Ok(());
        }

        note_pause(state);

        if self
            .controls
            .as_ref()
            .is_some_and(|controls| !controls.directory.join("paused").exists())
        {
            self.resume(state);

            if let Some(controls) = &mut self.controls {
                controls.reconcile(&state.sync.poll.clone(), state)?;
            }
        }

        Ok(())
    }
}
