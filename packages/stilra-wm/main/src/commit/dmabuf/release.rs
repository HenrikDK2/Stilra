use super::held;
use crate::state::State;

pub(crate) use wm_commit_model::release::Release;

/// `State` operations of this module.
pub(crate) trait DmabufReleaseStateOps {
    /// Releases what the next frame would, while the display is off or another session has
    /// it: no frame comes, and a program without a free buffer stops until one does.
    fn release_without_frame(&mut self);

    /// Releases submitted buffers and syncobj points using one surface snapshot shared
    /// by both passes. Nothing mutates the surfaces or release state between its build
    /// and last query.
    fn finish_dma_release(&mut self);
}

impl DmabufReleaseStateOps for State {
    fn release_without_frame(&mut self) {
        let drawing = self.render.gpu.as_ref().is_some_and(|gpu| {
            gpu.core.pending.is_some()
                || gpu.core.capture.holds_fence()
                || self.views.several() && !gpu.core.canvas.idle().unwrap_or(true)
        });

        if self.sync.release.pending() && !drawing {
            self.pointer.motion.note_client_event();
            self.sync.release.submit();
            self.finish_dma_release();
        }
    }

    fn finish_dma_release(&mut self) {
        let mut scratch = std::mem::take(&mut self.sync.release.holds_scratch);
        let mut held = held::Snapshot::new(&self.surfaces, &mut scratch);

        self.sync.release.release_submitted(&mut held);
        self.sync.release.holds_scratch = scratch;
    }
}
