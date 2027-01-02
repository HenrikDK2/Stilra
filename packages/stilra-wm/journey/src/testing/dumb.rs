//! Emulated KMS dumb buffers: a display that cannot scan out the renderer's images
//! (lavapipe on a real card) shows Vulkan frames copied into CPU-mapped buffers.

use super::{Fixture, Frame};
use std::time::Duration;
use wm_gpu_scene::emulated;

impl Fixture {
    /// Presents through two emulated dumb buffers (`true`): every Vulkan frame reads its
    /// damage back and the buffer it lands in copies that buffer's own damage, as
    /// `Session::draw` does; then redraws the whole output.
    pub fn dumb_buffers(&mut self, on: bool) {
        let buffers = on.then(|| emulated::Buffers::new(self.state.w, self.state.h));
        emulated::BUFFERS.set(buffers);
        self.state.dirty = wm_core::damage::Damage::full(self.state.w, self.state.h);
        crate::testing::Control::advance(self, Duration::ZERO);
    }

    /// The dumb buffer last presented, as packed BGRA.
    pub fn dumb_frame(&self) -> Frame {
        let bgra = emulated::BUFFERS
            .with_borrow(|buffers| buffers.as_ref().map(emulated::Buffers::shown))
            .expect("dumb buffers enabled");

        Frame {
            width: self.state.w as usize,
            height: self.state.h as usize,
            bgra,
        }
    }

    /// Time the CPU took to copy the last presented dumb buffer from the readback.
    pub fn dumb_copy_time(&self) -> Duration {
        emulated::BUFFERS
            .with_borrow(|buffers| buffers.as_ref().map_or(Duration::ZERO, |b| b.copy_time))
    }

    /// Pixels the CPU copied into the last presented dumb buffer.
    pub fn dumb_copied(&self) -> u64 {
        emulated::BUFFERS.with_borrow(|buffers| buffers.as_ref().map_or(0, |b| b.copied))
    }
}
