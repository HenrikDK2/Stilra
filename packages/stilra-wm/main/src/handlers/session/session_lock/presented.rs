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

use crate::session::idle::blank::IdleBlankState as _;
use crate::state::State;
use wayland_protocols::ext::session_lock::v1::server::ext_session_lock_v1 as lock;
use wm_links::contracts::confirm_lock;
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
