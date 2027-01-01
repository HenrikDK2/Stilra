//! Bookkeeping of a frame Vulkan does not compose: a client buffer presents directly.

use crate::commit::dmabuf::release::DmabufReleaseStateOps as _;
use crate::diagnostics::frames::DiagnosticsFramesState as _;
use crate::handlers::session::session_lock::presented::SessionLockPresentedState as _;
use crate::scanout::KmsScanoutState;
use crate::state::State;
use crate::trace::TraceState as _;

/// Entry behaviour of the compositor.
pub trait EntryState {
    /// Presents a frame already selected by `prepare_present`.
    fn present_direct(&mut self);
    fn compose(&mut self) -> bool;
    /// The presented client buffer is the frame: records its damage for captures.
    fn compose_pixels(&mut self) -> bool;
}

impl EntryState for State {
    fn present_direct(&mut self) {
        self.scan_out_fake();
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
                self.lock_frame_shown(self.clock.seq);
            }
        }
    }

    fn compose(&mut self) -> bool {
        let _compose = stilra_trace::profile::span!("compose");
        let start = crate::diagnostics::Frames::start(self.clock.presentation);
        let changed = self.compose_pixels();

        self.log_compose(start);

        changed
    }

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
