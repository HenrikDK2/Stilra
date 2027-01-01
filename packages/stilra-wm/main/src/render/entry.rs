//! Bookkeeping of a frame Vulkan does not compose: a client buffer presents directly.

use crate::backend::kms::scanout::scan_out_fake;
use crate::handlers::session_lock::presented::lock_frame_shown;
use crate::state::State;

impl State {
    /// Presents a frame already selected by `prepare_present`.
    pub(crate) fn present_direct(&mut self) {
        scan_out_fake(self);
        if self.direct.presented.is_none() {
            return;
        }

        let changed = self.compose();

        if !self.clock.fake_kms {
            self.sync.release.submit();
            self.finish_dma_release();
        }

        if changed {
            self.clock.seq += 1;
            self.trace_frame(None, self.clock.seq, false);
            // A fake KMS clock reports the frame with its flip instead.
            if !self.clock.fake_kms {
                lock_frame_shown(self, self.clock.seq);
            }
        }
    }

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
