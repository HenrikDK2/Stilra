//! Bookkeeping of a frame Vulkan does not compose: a client buffer presents directly.

use crate::state::State;

impl State {
    /// A frame whose client buffer presents directly (Vulkan composes nothing): plans the
    /// presentation and records the frame.
    pub(crate) fn present_direct(&mut self) {
        let changed = if self.outputs.len() > 1
            && self.dirty.is_empty()
            && self.direct.scanout.is_none()
            && self.direct.path == Some(crate::render::direct::PresentPath::Compose)
        {
            false
        } else {
            self.prepare_present();
            self.scan_out_fake();
            if self.direct.presented.is_none() {
                return;
            }
            self.compose()
        };

        if !self.clock.fake_kms {
            self.sync.release.submit();
            self.finish_dma_release();
        }

        if changed {
            self.clock.seq += 1;
            self.trace_frame(None, self.clock.seq, false);
            // A fake KMS clock reports the frame with its flip instead.
            if !self.clock.fake_kms {
                self.lock_frame_shown(self.clock.seq);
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
