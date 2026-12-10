use super::{Phase, Session, frame_trace, timing};
use crate::{handlers::content_type::Kind, state::State};
use std::io;
use wm_kms::plan::vrr::Want;

impl Session<'_> {
    pub(crate) fn profile_wait(&self, state: &State) -> Option<stilra_trace::profile::Span> {
        stilra_trace::profile::span!(
            "repaint-wait",
            [
                self.wait_reason(state),
                u64::from(self.callback_vblank.is_some()),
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
        } else if self.deadline.is_some() {
            3
        } else if self.callback_vblank.is_some() {
            2
        } else if state.dirty.is_empty() && !self.cursor_moved && !state.pending_callbacks() {
            1
        } else {
            0
        }
    }

    pub(super) fn cancel_repaint(&mut self) -> io::Result<()> {
        self.due = false;

        if self.deadline.take().is_some() {
            self.timer.set_at(0)?;
        }

        Ok(())
    }

    pub(super) fn wait_for_repaint(&mut self, sequence: u64) -> io::Result<bool> {
        if self.due {
            return Ok(false);
        }

        let Some(deadline) = self.timing.deadline(stilra_sys::time::monotonic_ns()) else {
            return Ok(false);
        };

        if self.deadline.is_none() {
            self.timer.set_at(deadline)?;
            self.deadline = Some(deadline);
            frame_trace::scheduled(sequence, deadline, self.timing.lead());
            stilra_trace::profile::instant!("repaint-scheduled", [deadline, 0, 0, 0]);
        }

        Ok(true)
    }

    pub(super) fn queue_vblank(&mut self, state: &mut State) -> io::Result<bool> {
        let Some(cookie) = self.vblank_cookie else {
            return Ok(false);
        };

        match self.plan.card.next_vblank(self.plan.pipe, cookie) {
            Ok(()) => {
                self.vblank_cookie = Some(cookie.wrapping_sub(1));

                if !self.enabled && timing::callbacks_only(state) {
                    self.callback_vblank = Some(cookie);
                    timing::submit_callback_vblank(state);
                } else {
                    self.pending = Some(cookie);
                    timing::submit(state);
                }

                Ok(true)
            }
            Err(error) if error.kind() == io::ErrorKind::Unsupported => {
                // Some drivers deliver flip events but do not expose standalone vblank events.
                self.vblank_cookie = None;
                stilra_log::info!("kms", "using page flips for callbacks without damage");
                Ok(false)
            }
            Err(error) => Err(error),
        }
    }
}

pub(super) fn may_tear(state: &State) -> bool {
    state.async_flip
        || (state.allow_tearing
            && state.surfaces.iter().any(|surface| {
                surface.rect.is_some()
                    && state.model.fullscreen(surface.id)
                    && (surface.tearing.current || surface.content_type.current() == Kind::Game)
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
                    Want::Game => state.content_kind(id) == Kind::Game,
                    Want::AdaptiveSync => state.allows_adaptive_sync(id),
                }
        })
    }
}
