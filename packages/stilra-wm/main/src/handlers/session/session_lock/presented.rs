//! `locked` and the watcher's `D` wait until the display shows the locked scene.
//!
//! Locking hides content in the scene at once, but outputs keep showing the
//! frame already queued. The first frame composed after locking repaints every
//! output (lock surfaces or the background colour). Its presentation, a KMS
//! page flip or a headless frame completion, confirms the lock. Monitors drawn one at a
//! time each need such a frame. Output changes during the wait require later ones. While the VT is away no frame can be
//! presented, so `locked` waits for the first flip after the VT returns. Without any monitor
//! nothing is displayed either, and `locked` need not wait. Outputs
//! that already show black (screen-off) count as showing the locked scene: nothing is
//! composed for them, and their wake repaints the locked scene first.

use super::{State, lock};
use crate::{session::idle::blank::IdleBlankState as _, trace::Event};
use wayland_server::Resource;
use wm_seat_model::session_lock::Presentation;

/// Sends `locked` now if the locked scene is shown, else after it is.
pub(super) fn announce_lock(state: &mut State, object: lock::ExtSessionLockV1) {
    let dark = all_outputs_dark(state);
    let presentation = &mut state.session.lock.presentation;
    // Nothing is displayed without monitors, and every later frame is locked.
    presentation.shown |= state.outputs.is_empty() || state.displays.unlit || dark;
    if presentation.shown {
        object.locked();
    } else {
        presentation.waiting = Some(object);
    }
}

/// Every output's black frame was presented and it sleeps or may sleep: no pixel of the desktop is
/// visible, and damage under them is cut, so no locked frame would ever be composed.
/// The first frame after a wake repaints the whole output, and the scene is locked.
fn all_outputs_dark(state: &State) -> bool {
    state
        .outputs
        .iter()
        .all(|output| state.output_may_sleep(output.id))
}

pub(super) fn reset_lock_presentation(state: &mut State) {
    state.session.lock.presentation = Presentation::default();
}

/// Behaviour of [`State`] for this module.
pub(crate) trait SessionLockPresentedState: Sized {
    /// The compositor showed the locked scene: owner may unlock and `D` may follow.
    fn lock_presented(&self) -> bool;

    /// The frame about to be composed is `seq + 1`.
    fn lock_composing(&mut self);

    /// The display shows frame `sequence` on the outputs it was drawn for.
    fn lock_frame_shown(&mut self, sequence: u64);
}

impl SessionLockPresentedState for State {
    /// The compositor showed the locked scene: owner may unlock and `D` may follow.
    fn lock_presented(&self) -> bool {
        self.session.lock.locked() && self.session.lock.presentation.shown
    }

    /// The frame about to be composed is `seq + 1`.
    fn lock_composing(&mut self) {
        if !self.session.lock.locked() || self.session.lock.presentation.shown {
            return;
        }

        let frame = self.clock.seq.wrapping_add(1);

        for output in self.outputs.iter().map(|output| output.id) {
            let presentation = &mut self.session.lock.presentation;
            // perf-ok: small fixed list (one entry per output).
            let known = presentation.seen.contains(&output)
                || presentation.frames.iter().any(|(id, _)| *id == output);

            if !known && self.views.draws(output) {
                presentation.frames.push((output, frame));
            }
        }
    }

    /// The display shows frame `sequence` on the outputs it was drawn for.
    fn lock_frame_shown(&mut self, sequence: u64) {
        self.black_frame_shown(sequence);

        if !self.session.lock.locked() || self.session.lock.presentation.shown {
            return;
        }

        let views = &self.views;
        let presentation = &mut self.session.lock.presentation;
        presentation.frames.retain(|&(output, frame)| {
            let landed = sequence >= frame && views.draws(output);

            if landed {
                presentation.seen.push(output);
            }

            !landed
        });
        let hidden = |output: &crate::state::Output| {
            // perf-ok: small fixed list (one entry per output).
            self.session.lock.presentation.seen.contains(&output.id)
                || self.output_may_sleep(output.id)
        };

        if !self.outputs.iter().all(hidden) {
            return;
        }

        confirm_lock(self, sequence);
    }
}

/// An output appeared or went away: its pixels need a later locked frame.
pub(crate) fn lock_outputs_changed(state: &mut State) {
    let presentation = &mut state.session.lock.presentation;

    if !presentation.shown {
        presentation.frames.clear();
        presentation.seen.clear();
    }
}

/// The last monitor is gone and its CRTC off. The output stays for programs, but shows
/// nothing until [`Self::display_returned`].
pub(crate) fn display_unlit(state: &mut State) {
    state.displays.unlit = true;

    if state.session.lock.locked() && !state.session.lock.presentation.shown {
        confirm_lock(state, state.clock.seq);
    }
}

fn confirm_lock(state: &mut State, sequence: u64) {
    let presentation = &mut state.session.lock.presentation;
    presentation.shown = true;
    state
        .trace
        .push(Event::Number("session-lock-shown", sequence));
    if let Some(object) = presentation.waiting.take()
        && state.session.lock.owns(&object)
        && object.is_alive()
    {
        object.locked();
    }
}
