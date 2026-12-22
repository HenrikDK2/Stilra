//! Bookkeeping of a frame Vulkan does not compose: a client buffer presents directly.

use crate::state::State;

impl State {
    pub fn compose(&mut self) -> bool {
        let _compose = stilra_trace::profile::span!("compose");
        let start = crate::diagnostics::Frames::start(self.clock.presentation);
        let changed = self.compose_pixels();

        self.log_compose(start);

        changed
    }

    /// The presented client buffer is the frame: records its damage for captures.
    fn compose_pixels(&mut self) -> bool {
        debug_assert!(
            self.direct.presented.is_some(),
            "Vulkan composes every other frame"
        );
        let changed = !self.dirty.is_empty();
        self.capture.record(&self.dirty);
        self.dirty.clear();

        changed
    }
}
