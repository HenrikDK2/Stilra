//! HDR output capture: an XRGB2101010 shm buffer receives the output's PQ pixels.
//!
//! The format is offered beside XRGB8888 while the output is HDR and its pixels
//! are readable (headless). A consumer that attaches such a buffer gets
//! the output's color description (BT.2020 primaries, PQ transfer); SDR stays
//! the default for every other buffer. Cursor sprites and exclusion masks are
//! SDR drawing operations, so exclusion rules turn the offer off.

use super::{Formats, Session};
use crate::state::State;
use wayland_server::Resource;
use wm_core::pixels::Pixels;

#[cfg(feature = "unit-tests")]
mod tests;

impl State {
    /// Keep incremental PQ pixels while any output reader can need them again.
    pub(super) fn release_unused_hdr_bytes(&mut self) {
        if self.capture.hdr_bytes.capacity() != 0 && !self.capture.reads_frame() {
            let bytes = std::mem::take(&mut self.capture.hdr_bytes);
            self.capture.jobs.release(&self.sync.poll, bytes);
        }
    }

    /// Whether a new session may offer the HDR format now.
    pub(crate) fn hdr_capture_available(&self) -> bool {
        self.capture.exclude.is_empty() && self.has_pq_pixels()
    }

    /// Keep a readable PQ image current even while exclusions temporarily
    /// prevent offering it. Scanout-only outputs never supply PQ to clients.
    pub(crate) fn has_pq_pixels(&self) -> bool {
        self.render
            .output_color
            .as_ref()
            .is_some_and(|output| matches!(output.pixels, Pixels::Memory(_)))
    }

    /// Copies the PQ words of the output into `capture.hdr_bytes`, one frame.
    ///
    /// `false` when the output no longer has readable PQ pixels.
    pub(crate) fn fill_hdr_bytes(&mut self) -> bool {
        if self.gpu_captured_hdr() {
            return self.capture.hdr_bytes.len() == self.frame.len();
        }

        let Some(output) = &self.render.output_color else {
            return false;
        };

        let Pixels::Memory(words) = &output.pixels else {
            return false;
        };

        let bytes = &mut self.capture.hdr_bytes;
        bytes.resize(words.len() * 4, 0);

        for (chunk, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words.iter()) {
            *chunk = word.to_le_bytes();
        }

        true
    }
}

impl Session {
    /// The pending frame's buffer asks for HDR pixels.
    pub(crate) fn wants_hdr(&self) -> bool {
        self.formats == Formats::SdrAndHdr
            && self
                .frame
                .as_ref()
                .and_then(|frame| frame.buffer.as_ref())
                .and_then(|buffer| buffer.data::<wm_buffer::shm::Buffer>())
                .is_some_and(|shm| shm.ten_bit)
    }
}
