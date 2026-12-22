use super::{Head, Phase, frame_trace, timing};
use crate::{commit::hints::ContentKind, state::State};
use std::io;
use stilra_sys::event::Timer;
use wm_kms::plan::vrr::Want;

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

    pub(super) fn queue_vblank(&mut self, state: &mut State) -> io::Result<bool> {
        let cookie = match self
            .vblank
            .request(|cookie| self.plan.card.next_vblank(self.plan.pipe, cookie))
        {
            Ok(cookie) => cookie,
            Err(error) => {
                stilra_log::warn!("kms", "vblank request failed ({error}); using page flip");
                return Ok(false);
            }
        };
        let Some(cookie) = cookie else {
            return Ok(false);
        };

        if !self.vrr.enabled && timing::callbacks_only(state) {
            self.vblank.track(cookie, state);
        } else {
            self.pending = Some(cookie);
            timing::submit(state);
        }
        Ok(true)
    }
}

pub(super) fn may_tear(state: &State) -> bool {
    state.direct.async_flip
        || (state.direct.allow_tearing
            && state.model.has_fullscreen()
            && state.surfaces.iter().any(|surface| {
                surface.rect.is_some()
                    && (surface.hints.tearing.current
                        || surface.hints.content_type.current() == ContentKind::Game)
                    && state.model.fullscreen(surface.id)
            }))
}

/// What the VRR policy asks of the current fullscreen window (`wm_kms::plan::vrr::Want`):
/// false without a fullscreen window.
#[inline]
pub(super) fn vrr_wants(state: &State) -> impl FnOnce(Want) -> bool + '_ {
    move |want| {
        state.model.current().is_some_and(|id| {
            state.model.fullscreen(id)
                && match want {
                    Want::Game => state.content_kind(id) == ContentKind::Game,
                    Want::AdaptiveSync => state.allows_adaptive_sync(id),
                }
        })
    }
}
