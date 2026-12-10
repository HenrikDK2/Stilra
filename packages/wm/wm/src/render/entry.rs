//! Select the software composition path for an output frame.

use super::hdr_surface;
use crate::state::State;

impl State {
    pub fn compose(&mut self) -> bool {
        let _compose = stilra_trace::profile::span!("compose");
        let start = crate::diagnostics::Frames::start(self.presentation_clock);
        let changed = self.compose_pixels();

        self.log_compose(start);

        changed
    }

    fn compose_pixels(&mut self) -> bool {
        if self.presented.is_some() {
            if self.first_buffer.is_some() {
                self.import_first_buffer(false);
            }

            let changed = !self.dirty.is_empty();
            self.capture.record(&self.dirty);
            self.dirty.clear();
            return changed;
        }

        cpu_frames::count();
        self.ensure_software_frame();
        self.prepare_overview();
        self.materialize_visible_scaled_pixels();

        if self.first_buffer.is_some()
            && let Some(visible) = self.import_first_buffer(true)
        {
            return self.compose_scene::<false>(Some(visible), None);
        }

        let frame_image = self.frame_image;

        if self.compose_frame_image() {
            return true;
        }

        hdr_surface::plan(self);

        if self.effects_enabled {
            self.compose_scene::<true>(None, None)
        } else {
            self.compose_scene::<false>(
                None,
                frame_image.and_then(|image| image.full_window(self.bounds())),
            )
        }
    }
}

/// Frames the CPU path composed, besides those a test pinned to it as an oracle. Vulkan
/// composes every frame; a count above zero names a choice point still left.
pub(crate) mod cpu_frames {
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNT: AtomicU64 = AtomicU64::new(0);

    pub(super) fn count() {
        if crate::gpu::cpu_pinned() {
            return;
        }

        if COUNT.fetch_add(1, Ordering::Relaxed) == 0 {
            stilra_log::warn!("renderer", "a frame was composed on the CPU path");
        }
    }

    /// Unpinned CPU-composed frames in this process.
    #[cfg(feature = "testing")]
    pub(crate) fn total() -> u64 {
        COUNT.load(Ordering::Relaxed)
    }
}
