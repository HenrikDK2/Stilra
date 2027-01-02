//! A monitor that is turned off.

use crate::head::Head;
use wm_gpu_frame::scanout::Retirement;

/// This long after its CRTC went off the driver has let go of the last picture of a monitor.
pub const LETTING_GO_NS: u64 = 1_000_000_000;

/// What the driver may still read of a monitor that is turned off.
pub struct Gone<'a> {
    /// Owns the framebuffers in memory of the CPU.
    pub head: Head<'a>,
    /// Those of client buffers and of the renderer.
    pub framebuffers: Vec<u32>,
    /// Those a change of its mode or colours replaced.
    pub replaced: Retirement,
}

impl Gone<'_> {
    pub fn crtc(&self) -> u32 {
        self.head.plan.crtc
    }
}

impl Drop for Gone<'_> {
    fn drop(&mut self) {
        for fb in self.framebuffers.drain(..) {
            if let Err(error) = self.head.plan.card.remove_fb(fb) {
                stilra_log::warn!("kms", "remove a gone monitor's framebuffer: {error}");
            }
        }

        self.replaced.free();
    }
}
