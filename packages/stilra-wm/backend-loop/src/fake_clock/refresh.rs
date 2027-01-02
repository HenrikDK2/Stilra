use super::{Clock, Wake, controls, note_pause, timing};
use std::io;
use stilra_sys::event::Timer;
use stilra_sys::time::monotonic_ns;
use stilra_sys_display::drm::FlipEvent;
use wm_render::frame_callbacks::FrameCallbacksState as _;
use wm_state::State;

impl Clock {
    pub(super) fn arm_flip(&mut self, timer: &Timer, flip: bool, submitted: u64) -> io::Result<()> {
        // A repaint can cross a refresh boundary before the frame is ready.
        self.timing.frame_done(submitted);

        let at = if self.enabled {
            // A variable-refresh fake accepts the next frame as soon as it is submitted.
            submitted
        } else {
            self.timing.next_vblank(submitted)
        };
        let held = flip
            && self
                .controls
                .as_ref()
                .is_some_and(controls::Controls::hold_flip);
        if held {
            eprintln!("fake KMS flip held");
        } else {
            timer.set_at(at)?;
        }

        self.wake = Some(Wake::Complete { at, flip, held });

        Ok(())
    }

    pub(super) fn waiting_callback_vblank(&self, state: &State, enabled: bool) -> bool {
        self.callback_at.is_some()
            && (state.dirty.is_empty()
                || enabled != self.enabled
                || wm_backend_kms::pacing::may_tear(
                    state,
                    enabled,
                    wm_scanout_model::flip_mode::FlipMode::Vsync,
                ))
    }

    /// Checks non-flip pending work in one pass, arming a callback vblank directly
    /// when eligible or returning any precomputed occlusion buffer for `submit`.
    pub(super) fn non_flip_vblank(
        &mut self,
        state: &mut State,
        enabled: bool,
    ) -> io::Result<Option<Option<Vec<u32>>>> {
        let Some(check) = state.pending_callback_check() else {
            return Ok(None);
        };

        if !enabled && check.callbacks_only {
            self.arm_callback_vblank(state, check.hidden)?;
            return Ok(None);
        }

        Ok(Some(check.hidden))
    }

    fn callback_timer(&self) -> io::Result<&Timer> {
        self.callback_timer
            .as_ref()
            .ok_or_else(|| io::Error::other("no callback vblank timer is registered"))
    }

    pub(super) fn arm_callback_vblank(
        &mut self,
        state: &mut State,
        hidden: Option<Vec<u32>>,
    ) -> io::Result<()> {
        let at = self.timing.next_vblank(monotonic_ns());
        self.callback_timer()?.set_at(at)?;
        self.callback_at = Some(at);
        timing::submit_callback_vblank(state, hidden);

        Ok(())
    }

    pub fn callback_vblank(&mut self, state: &mut State) -> io::Result<()> {
        let Some(at) = self.callback_at else {
            return Ok(());
        };

        match self.callback_timer()?.consume_shared() {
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
            self.callback_timer()?.set_at(0)?;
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
