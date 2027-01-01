//! What a change of the output list does to the pointer and to a window drag.

use super::outputs;
use crate::capture::CaptureLifecycle as _;
use crate::commit::cursor_surface::follow_cursor_scale;
use crate::drag::DragState as _;
use crate::handlers::output::globals::announce_scale;
use crate::handlers::session_lock::presented::lock_outputs_changed;
use crate::input::pointer::PointerEventState as _;
use crate::output::output_size::{damage_output_layout, repack_outputs, sync_output_monitors};
use crate::output::outputs::{output_at, trace_outputs};
use crate::state::State;
use crate::state::access::AccessState as _;
use crate::window_management::arrange::ArrangeState as _;

/// Where the pointer was before the outputs changed.
pub(super) struct PointerSpot {
    /// Id of its output.
    output: u32,
    /// Position in physical pixels from the output's top-left corner.
    local: (f64, f64),
    /// Position in the global logical space.
    logical: (f64, f64),
}

/// Runs `change`, which edits the lists of plugged and unplugged outputs and tells
/// whether it did, then lays everything out for the new ones. The caller arranges.
pub(super) fn change_outputs(state: &mut State, change: impl FnOnce(&mut State) -> bool) -> bool {
    let spot = pointer_spot(state);

    if !change(state) {
        return false;
    }

    let dragged = state.drag.map(|drag| drag.id);

    if let Some(id) = dragged {
        state.cancel_window_drag(id);
    }

    repack_outputs(state);
    lock_outputs_changed(state);
    trace_outputs(state);
    damage_output_layout(state, state.bounds());
    announce_scale(state);
    let focused = state.model.focused_monitor_id();
    sync_output_monitors(state);
    state.captures_follow_outputs();

    // The drag may have held the window over an output that left.
    if let Some(id) = dragged
        && state.model.floating(id)
        && let Some(rect) = state.model.rect(id)
    {
        state.model.place(id, rect);
    }

    if !keep_pointer(state, &spot) {
        if focused == spot.output {
            let index = output_at(state, state.pointer.hover.position);
            state.model.focus_monitor(index);
        }

        state.arrange();
        let (x, y) = state.pointer.hover.position;
        state.repoint(0, x, y);
    }

    true
}

/// Puts the pointer in the middle of the primary output, where the session starts,
/// unless that is the first one anyway.
pub(super) fn start_on_primary(state: &mut State) {
    let primary = state.displays.monitors.primary(&state.outputs);

    if primary > 0 {
        let area = state.outputs[primary].canvas;
        state.pointer.hover.position = (
            f64::from(area.x + area.w / 2),
            f64::from(area.y + area.h / 2),
        );
        follow_cursor_scale(state);
    }
}

pub(super) fn pointer_spot(state: &State) -> PointerSpot {
    let position = state.pointer.hover.position;
    let output = &state.outputs[output_at(state, position)];

    PointerSpot {
        output: output.id,
        local: (
            position.0 - f64::from(output.canvas.x),
            position.1 - f64::from(output.canvas.y),
        ),
        logical: output.to_logical(position),
    }
}

/// Puts the pointer back where it was on its output, else on the nearest one. Returns
/// whether its output is still there.
pub(super) fn keep_pointer(state: &mut State, spot: &PointerSpot) -> bool {
    let stays = state
        .outputs
        .iter()
        .position(|output| output.id == spot.output);

    state.pointer.hover.position = if let Some(index) = stays {
        let area = state.outputs[index].canvas;
        let last = |start: i32, size: i32| f64::from(start + size) - 1.;

        (
            (f64::from(area.x) + spot.local.0).min(last(area.x, area.w)),
            (f64::from(area.y) + spot.local.1).min(last(area.y, area.h)),
        )
    } else {
        let index = outputs::index_at_logical(&state.outputs, spot.logical);
        state.outputs[index].to_canvas_inside(spot.logical)
    };
    follow_cursor_scale(state);

    stays.is_some()
}

#[cfg(feature = "unit-tests")]
mod tests;
