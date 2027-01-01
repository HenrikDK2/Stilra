//! Portal output streams that publish the composed PQ image in packed MemFd slots.


use crate::state::State;
use std::sync::Arc;
use wm_core::pixels::Pixels;

pub(crate) use wm_capture_model::XR30;

impl State {
    pub(super) fn share_pq_pixels(&self) -> Option<&Arc<Vec<u32>>> {
        let Pixels::Memory(words) = &self.render.output_color.as_ref()?.pixels else {
            return None;
        };

        self.capture.exclude.is_empty().then_some(words)
    }
}

