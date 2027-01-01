//! Following the focused monitor with the workspace cards.

use super::*;
use stilra_sys::time::monotonic_ns;

pub(super) fn sync(state: &mut State) {
    if state.render.anim.overview.session.is_none() {
        return;
    }

    let monitor = state.model.focused_monitor();
    let cards = state.overview_cards(monitor);
    let overview = &mut state.render.anim.overview;

    if overview.cards == cards && overview.output == Some(monitor) {
        return;
    }

    let moved = overview.output != Some(monitor);
    overview.cards = cards;
    overview.output = Some(monitor);

    // The monitor it left shows the desktop again.
    if moved {
        state.dirty.add(state.bounds());
    } else {
        state.refresh_overview(true);
    }

    // A held click belongs to the layout that received the press.
    state.overview_hit(None);
    let pointer = &mut state.render.anim.overview.pointer;

    if let Some(id) = pointer.pressed() {
        pointer.forget(id);
    }

    if cards.is_none() {
        // Closing from here leaves the pointer to route: a frame may be drawing.
        if let Some(session) = state.render.anim.overview.session.take() {
            state.close_overview(monotonic_ns(), session.enabled);
            state.render.anim.overview.repoint |= session.enabled;
        }
    } else {
        state.overview_pointer();
    }
}
