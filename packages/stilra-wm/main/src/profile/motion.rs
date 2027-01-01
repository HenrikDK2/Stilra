//! Per-pointer-motion evidence; the State-free probes live in `wm_profile_probe::motion`.
use crate::state::access::AccessState as _;
use std::cell::Cell;
use stilra_trace::profile;

pub(crate) use wm_profile_probe::motion::*;

thread_local! {
    static LAST_POSITION: Cell<(i32, i32)> = const { Cell::new((i32::MIN, 0)) };
}

/// Profile motion behaviour of the compositor.
pub(crate) trait ProfileMotionState {
    /// A headless output has no cursor plane: each frame after a pointer move presents the
    /// cursor through the GPU pass (Vulkan) or a CPU blend (software), and says why.
    fn note_headless_cursor(&self);
    /// Record the damage the next compose covers; empty damage is a redraw without damage.
    fn note_compose_damage(&self);
}

impl ProfileMotionState for crate::State {
    fn note_headless_cursor(&self) {
        if !profile::enabled() {
            return;
        }

        let position = (
            self.pointer.hover.position.0 as i32,
            self.pointer.hover.position.1 as i32,
        );

        if LAST_POSITION.replace(position) != position {
            cursor_path(if self.render.gpu.is_some() {
                PATH_GPU_PASS
            } else {
                PATH_CPU
            });
            refused(Refusal::NoPlane);
        }
    }

    fn note_compose_damage(&self) {
        if !profile::enabled() {
            return;
        }

        let pixels = |rect: wm_core::layout::Rect| (rect.w.max(0) as u64) * (rect.h.max(0) as u64);
        let (rects, damaged) = self.dirty.iter().fold((0, 0), |(count, area), rect| {
            (count + 1, area + pixels(rect))
        });
        compose(rects, damaged, pixels(self.bounds()));
    }
}
