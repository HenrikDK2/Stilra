//! Portal output streams that publish the composed PQ image in packed MemFd slots.

use super::source::ShareSource;
use super::{stream::Stream, stream_cursor::Mode};

use crate::state::State;
use std::sync::Arc;
use wm_core::pixels::Pixels;

pub(crate) const XR30: u32 = u32::from_le_bytes(*b"XR30");

impl State {
    pub(super) fn share_pq_pixels(&self) -> Option<&Arc<Vec<u32>>> {
        let Pixels::Memory(words) = &self.render.output_color.as_ref()?.pixels else {
            return None;
        };

        self.capture.exclude.is_empty().then_some(words)
    }
}

impl super::Capture {
    pub(crate) fn reads_pq_stream(&self) -> bool {
        self.streams.iter().any(|stream| stream.pq_offered)
    }
}

impl Stream {
    pub(crate) fn offers_pq(&self, readable: bool) -> bool {
        readable
            && self.cursor.mode != Mode::Embedded
            && matches!(self.source, ShareSource::Output { .. })
    }
}
