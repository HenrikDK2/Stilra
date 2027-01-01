//! Client dma-bufs imported as KMS framebuffers.
use std::io;
use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};
use wm_kms_scanout::scanout::{
    device::{Device, FbSource},
    request::{Assignment, Prop},
};

/// Imports kept beyond this are freed oldest first once off screen. A client swapchain
/// has two to four buffers per surface.
pub const MAX_IMPORTS: usize = 16;

/// Framebuffers per `wl_buffer`. A framebuffer lives until its buffer is destroyed (or
/// evicted) and no queued or displayed request shows it.
#[derive(Default)]
pub struct Imports {
    pub entries: Vec<(WlBuffer, u32)>,
    pub queued: Vec<u32>,
    pub displayed: Vec<u32>,
}

impl Imports {
    /// The framebuffer of `buffer`, importing `image` on first use.
    pub fn fb(
        &mut self,
        device: &mut (impl Device + ?Sized),
        buffer: &WlBuffer,
        image: &FbSource<'_>,
        request: &[Assignment],
    ) -> io::Result<u32> {
        if let Some((_, fb)) = self.entries.iter().find(|(known, _)| known == buffer) {
            return Ok(*fb);
        }

        self.sweep(device, request);

        let fb = device.add_fb(image)?;
        self.entries.push((buffer.clone(), fb));

        Ok(fb)
    }

    /// Every owned import, including buffers still queued or displayed.
    pub fn into_framebuffers(self) -> impl Iterator<Item = u32> {
        self.entries.into_iter().map(|(_, fb)| fb)
    }

    pub fn in_use(&self, fb: u32) -> bool {
        self.queued.contains(&fb) || self.displayed.contains(&fb)
    }

    /// Frees framebuffers of destroyed buffers, and the oldest beyond [`MAX_IMPORTS`],
    /// unless a queued or displayed request still shows them.
    pub fn sweep(&mut self, device: &mut (impl Device + ?Sized), request: &[Assignment]) {
        let mut excess = self.entries.len().saturating_sub(MAX_IMPORTS - 1);
        let (queued, displayed) = (&self.queued, &self.displayed);
        let referenced = |fb: &u32| {
            // Each of these lists holds at most one atomic request's fixed plane slots.
            queued.contains(fb)
                || displayed.contains(fb)
                || request
                    .iter()
                    .any(|entry| entry.prop == Prop::FbId && entry.value == u64::from(*fb))
        };

        self.entries.retain(|(buffer, fb)| {
            let evict = !buffer.is_alive() || excess > 0;
            if evict && !referenced(fb) {
                excess = excess.saturating_sub(1);
                device.remove_fb(*fb);
                return false;
            }

            true
        });
    }

    /// Records the framebuffers of a committed request.
    pub fn queue(&mut self, request: &[Assignment]) {
        self.queued.clear();

        let shown = request
            .iter()
            .filter(|assignment| assignment.prop == Prop::FbId && assignment.value != 0)
            .map(|assignment| assignment.value as u32);
        self.queued.extend(shown);
    }

    /// The queued request is on screen; framebuffers only the old one showed can go.
    pub fn flip(&mut self, device: &mut (impl Device + ?Sized)) {
        std::mem::swap(&mut self.queued, &mut self.displayed);
        self.queued.clear();

        if self
            .entries
            .iter()
            .any(|(buffer, fb)| !buffer.is_alive() && !self.in_use(*fb))
        {
            self.sweep(device, &[]);
        }
    }
}
