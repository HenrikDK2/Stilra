use super::{frame_trace, head::Head, timing};
use crate::render::direct::DirectState;
use crate::trace::Event;
use crate::{
    commit::hints::{ContentKind, HintsStateOps as _},
    render::{frame_callbacks::FrameCallbacksState as _, views::frame::ViewsFrameState as _},
    state::State,
};
use std::io;
use stilra_sys::event::Timer;
use wm_kms::plan::{Result, vrr::Want};
use wm_kms_api::phase::Phase;

/// When the display composes its next frame.
pub(super) struct Pace {
    pub timing: timing::Timing,
    /// What the repaint timer is set to.
    pub deadline: Option<u64>,
    pub timer: Timer,
    /// The deadline passed: draw now.
    pub due: bool,
}

impl Pace {
    pub(super) fn new(timing: timing::Timing, timer: Timer) -> Self {
        Self {
            timing,
            deadline: None,
            timer,
            due: false,
        }
    }
}

impl Head<'_> {
    /// The repaint timer fired. The wakeup counter counts every fire of the timer fd; the
    /// `frame-repaint-wake` span exists only when a deadline was still armed. A fire whose
    /// deadline was cancelled or reset meanwhile (`cancel_repaint`, a session reset) counts as
    /// a wakeup with no span and no work, so wakeups >= spans by exactly those stale fires. A pause
    /// or output change earlier in the same batch does that, and must not end the session.
    pub(crate) fn repaint_wake(&mut self, state: &mut State) -> Result<()> {
        if !self.pace.timer.expired()? {
            return Ok(());
        }

        if let Some(deadline) = self.pace.deadline.take() {
            self.pace.due = true;
            // This wake starts the frame's composition: the flip event paced it,
            // the deadline lets later commits and pointer motion into the frame.
            stilra_sys::event::note_work();
            self.pace.timing.wake(deadline);
            self.pace.timing.woke(stilra_sys::time::monotonic_ns());
            frame_trace::wake(state.clock.seq.wrapping_add(1), deadline, || {
                self.pace.timing.next_vblank(deadline)
            });
            state
                .trace
                .push(Event::Number("kms-repaint-deadline", deadline));
        }

        Ok(())
    }

    pub(super) fn profile_wait(&self, state: &State) -> Option<stilra_trace::profile::Span> {
        stilra_trace::profile::span!(
            "repaint-wait",
            [
                self.wait_reason(state),
                u64::from(self.vblank.pending()),
                0,
                0
            ]
        )
    }

    fn wait_reason(&self, state: &State) -> u64 {
        // Trace contract: unknown, no demand, pending flip/vblank, timer pacing.
        if self.phase != Phase::Active {
            0
        } else if self.pending.is_some() {
            2
        } else if self.pace.deadline.is_some() {
            3
        } else if self.vblank.pending() {
            2
        } else if state.dirty.is_empty() && !self.pointer.moved && !state.pending_callbacks() {
            1
        } else {
            0
        }
    }

    pub(super) fn cancel_repaint(&mut self) -> io::Result<()> {
        self.pace.due = false;

        if self.pace.deadline.take().is_some() {
            self.pace.timer.set_at(0)?;
        }

        Ok(())
    }

    pub(super) fn wait_for_repaint(&mut self, sequence: u64) -> io::Result<bool> {
        if self.pace.due {
            return Ok(false);
        }

        let Some(deadline) = self.pace.timing.deadline(stilra_sys::time::monotonic_ns()) else {
            return Ok(false);
        };

        if self.pace.deadline.is_none() {
            self.pace.timer.set_at(deadline)?;
            self.pace.deadline = Some(deadline);
            frame_trace::scheduled(sequence, deadline, self.pace.timing.lead());
            stilra_trace::profile::instant!("repaint-scheduled", [deadline, 0, 0, 0]);
        }

        Ok(true)
    }

    pub(super) fn queue_vblank(
        &mut self,
        state: &mut State,
        check: crate::render::frame_callbacks::PendingCallbacks,
    ) -> io::Result<bool> {
        let cookie = match self
            .vblank
            .request(|cookie| self.plan.card.next_vblank(self.plan.pipe, cookie))
        {
            Ok(Some(cookie)) => cookie,
            Ok(None) => {
                check.recycle(state);
                return Ok(false);
            }
            Err(error) => {
                check.recycle(state);
                stilra_log::warn!("kms", "vblank request failed ({error}); using page flip");
                return Ok(false);
            }
        };

        if !self.vrr.enabled && check.callbacks_only {
            self.vblank.track(cookie, state, check.hidden);
        } else {
            self.pending = Some(cookie);
            timing::submit(state, check.hidden);
        }

        Ok(true)
    }

    pub(super) fn may_tear(&self, state: &State, vrr_enabled: bool) -> bool {
        may_tear(state, vrr_enabled, self.flip_mode)
    }
}

pub(super) fn may_tear(
    state: &State,
    vrr_enabled: bool,
    flip_mode: wm_scanout_model::flip_mode::FlipMode,
) -> bool {
    !vrr_enabled
        && flip_mode != wm_scanout_model::flip_mode::FlipMode::AsyncRejected
        && state.may_async_flip()
}

/// What the VRR policy asks of the fullscreen window of the monitor at hand
/// (`wm_kms::plan::vrr::Want`): false without one.
#[inline]
pub(super) fn vrr_wants(state: &State) -> impl FnOnce(Want) -> bool + '_ {
    move |want| {
        state.drawn_fullscreen().is_some_and(|id| match want {
            Want::Game => state.content_kind(id) == ContentKind::Game,
            Want::AdaptiveSync => state.allows_adaptive_sync(id),
        })
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
