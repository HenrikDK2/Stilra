//! What a change of the output list does to the pointer and to a window drag.

use super::outputs;
use crate::handlers::session_lock::presented::lock_outputs_changed;
use crate::state::State;

/// Where the pointer was before the outputs changed.
pub(super) struct PointerSpot {
    /// Id of its output.
    output: u32,
    /// Position in physical pixels from the output's top-left corner.
    local: (f64, f64),
    /// Position in the global logical space.
    logical: (f64, f64),
}

impl State {
    /// Runs `change`, which edits the lists of plugged and unplugged outputs and tells
    /// whether it did, then lays everything out for the new ones. The caller arranges.
    pub(super) fn change_outputs(&mut self, change: impl FnOnce(&mut Self) -> bool) -> bool {
        let spot = self.pointer_spot();

        if !change(self) {
            return false;
        }

        let dragged = self.drag.map(|drag| drag.id);

        if let Some(id) = dragged {
            self.cancel_window_drag(id);
        }

        self.repack_outputs();
        lock_outputs_changed(self);
        self.trace_outputs();
        self.damage_output_layout(self.bounds());
        self.announce_scale();
        let focused = self.model.focused_monitor_id();
        self.sync_output_monitors();
        self.captures_follow_outputs();

        // The drag may have held the window over an output that left.
        if let Some(id) = dragged
            && self.model.floating(id)
            && let Some(rect) = self.model.rect(id)
        {
            self.model.place(id, rect);
        }

        if !self.keep_pointer(&spot) {
            if focused == spot.output {
                let index = self.output_at(self.pointer.hover.position);
                self.model.focus_monitor(index);
            }

            self.arrange();
            let (x, y) = self.pointer.hover.position;
            self.repoint(0, x, y);
        }

        true
    }

    /// Puts the pointer in the middle of the primary output, where the session starts,
    /// unless that is the first one anyway.
    pub(super) fn start_on_primary(&mut self) {
        let primary = self.displays.monitors.primary(&self.outputs);

        if primary > 0 {
            let area = self.outputs[primary].canvas;
            self.pointer.hover.position = (
                f64::from(area.x + area.w / 2),
                f64::from(area.y + area.h / 2),
            );
            self.follow_cursor_scale();
        }
    }

    pub(super) fn pointer_spot(&self) -> PointerSpot {
        let position = self.pointer.hover.position;
        let output = &self.outputs[self.output_at(position)];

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
    pub(super) fn keep_pointer(&mut self, spot: &PointerSpot) -> bool {
        let stays = self
            .outputs
            .iter()
            .position(|output| output.id == spot.output);

        self.pointer.hover.position = if let Some(index) = stays {
            let area = self.outputs[index].canvas;
            let last = |start: i32, size: i32| f64::from(start + size) - 1.;

            (
                (f64::from(area.x) + spot.local.0).min(last(area.x, area.w)),
                (f64::from(area.y) + spot.local.1).min(last(area.y, area.h)),
            )
        } else {
            let index = outputs::index_at_logical(&self.outputs, spot.logical);
            self.outputs[index].to_canvas_inside(spot.logical)
        };
        self.follow_cursor_scale();

        stays.is_some()
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
