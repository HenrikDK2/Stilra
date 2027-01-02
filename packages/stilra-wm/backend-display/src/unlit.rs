//! A display that has no monitor left.

use wm_links::contracts::confirm_lock;
use wm_state::State;

/// The last monitor is gone and its CRTC off. The output stays for programs, but shows
/// nothing until the display returns.
pub fn display_unlit(state: &mut State) {
    state.displays.unlit = true;

    if state.session.lock.locked() && !state.session.lock.presentation.shown {
        confirm_lock(state, state.clock.seq);
    }
}
