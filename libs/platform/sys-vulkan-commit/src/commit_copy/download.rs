//! Synchronous texture download and pending commit overlay.
pub mod resample;
pub mod timing;
use super::super::constants::{
    VK_ACCESS_SHADER_READ_BIT, VK_ACCESS_TRANSFER_WRITE_BIT, VK_IMAGE_LAYOUT_GENERAL,
    VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
};
use super::super::texture::Texture;
use super::super::upload_region::region_copy;
use super::super::{Canvas, ffi::*, host_pixels::HostPixels, staging::Staging};
use super::{Area, BYTES_PER_PIXEL, Destination};
use resample::Layout;
use std::io::{Error, Result};
use std::rc::Rc;
use stilra_sys::memory::PixelMemory;
use timing::Observe;
pub use timing::TextureReadTiming;

const BUFFER_USAGE_TRANSFER_DST: u32 = 0x2;

/// `Canvas` methods of this module.
pub trait CanvasDownload {
    /// Rebuilds packed BGRA pixels in fresh storage, including unsubmitted commits.
    /// Only private, unpublished pages can be a GPU destination. A failed transfer
    /// must never leave a caller holding memory that the device may still write.
    fn read_texture_pixels(&mut self, id: u32, size: usize) -> Result<PixelMemory>;

    /// The same owned download, with host intervals for completed stages.
    fn timed_texture_pixels(
        &mut self,
        id: u32,
        size: usize,
    ) -> (Result<PixelMemory>, TextureReadTiming);

    fn read_pixels_inner(
        &mut self,
        id: u32,
        size: usize,
        observer: &mut impl Observe,
    ) -> Result<PixelMemory>;

    /// Reads texture `id` as packed BGRA rows into `out`, then overlays the commits
    /// no frame has uploaded yet. Waits for the frame in flight.
    fn read_texture(&mut self, id: u32, out: &mut [u8]) -> Result<()>;

    fn read_staging(&mut self, id: u32, out: &mut [u8], observer: &mut impl Observe) -> Result<()>;

    fn read_source(&self, id: u32, len: usize) -> Result<Rc<Texture>>;

    fn download_texture(
        &mut self,
        texture: Rc<Texture>,
        target: Destination,
        observer: &mut impl Observe,
    ) -> Result<Destination>;

    fn overlay_commits(&self, id: u32, layout: Layout, out: &mut [u8]);

    /// # Safety
    /// `image` and `buffer` are live on this canvas's device, hold `width` by `height`
    /// pixels and outlive the frame; `image` is in `GENERAL` and the slot records outside a
    /// render pass.
    unsafe fn record_texture_read(&self, image: Handle, buffer: Handle, width: u32, height: u32);
}

impl CanvasDownload for Canvas {
    #[inline]
    fn read_texture_pixels(&mut self, id: u32, size: usize) -> Result<PixelMemory> {
        self.read_pixels_inner(id, size, &mut ())
    }

    #[inline]
    fn timed_texture_pixels(
        &mut self,
        id: u32,
        size: usize,
    ) -> (Result<PixelMemory>, TextureReadTiming) {
        let mut timing = TextureReadTiming::default();
        let pixels = self.read_pixels_inner(id, size, &mut timing);
        (pixels, timing)
    }

    fn read_pixels_inner(
        &mut self,
        id: u32,
        size: usize,
        observer: &mut impl Observe,
    ) -> Result<PixelMemory> {
        let texture = self.read_source(id, size)?;
        observer.measure(|t| &mut t.previous, || self.slot.confirm_completion())?;
        let mut pixels =
            observer.measure(|t| &mut t.allocation, || PixelMemory::for_full_write(size));
        let imported = observer.measure(
            |t| &mut t.import,
            || {
                pixels.pin().and_then(|pin| {
                    HostPixels::import(&self.graphics, &pin, BUFFER_USAGE_TRANSFER_DST).ok()
                })
            },
        );

        if let Some(host) = imported {
            let layout = Layout::of(&texture);
            self.download_texture(texture, Destination::Pages(host), observer)?;
            observer.measure(
                |t| &mut t.overlay,
                || self.overlay_commits(id, layout, &mut pixels),
            );
        } else {
            self.read_staging(id, &mut pixels, observer)?;
        }

        Ok(pixels)
    }

    #[inline]
    fn read_texture(&mut self, id: u32, out: &mut [u8]) -> Result<()> {
        self.read_staging(id, out, &mut ())
    }

    fn read_staging(&mut self, id: u32, out: &mut [u8], observer: &mut impl Observe) -> Result<()> {
        let texture = self.read_source(id, out.len())?;
        let layout = Layout::of(&texture);
        self.slot.wait()?;
        let staging = observer.measure(
            |t| &mut t.staging,
            || Staging::readback(self.graphics.clone(), out.len(), BUFFER_USAGE_TRANSFER_DST),
        )?;
        let staging = Destination::Staging(staging);
        if let Destination::Staging(result) = self.download_texture(texture, staging, observer)? {
            // SAFETY: `download_texture` waited for the whole copy.
            let bytes = unsafe { result.dump_bytes() };
            observer.measure(|t| &mut t.copy, || out.copy_from_slice(bytes));
        }
        observer.measure(|t| &mut t.overlay, || self.overlay_commits(id, layout, out));
        Ok(())
    }

    fn read_source(&self, id: u32, len: usize) -> Result<Rc<Texture>> {
        // A discarded upload never submitted the initial transition to GENERAL.
        if self.created.contains(&id) {
            return Err(Error::other("texture has not been submitted"));
        }

        let texture = self
            .textures
            .get(&id)
            .ok_or_else(|| Error::other("unknown texture"))?;
        let [width, height] = texture.size();
        let size = width as usize * height as usize * BYTES_PER_PIXEL;

        if texture.pixel_bytes() != BYTES_PER_PIXEL || len != size {
            return Err(Error::other("texture readback size mismatch"));
        }

        if let Some(pending) = self.commits.pending.get(&id) {
            texture.check_commits(pending)?;
        }
        Ok(texture.clone())
    }

    fn download_texture(
        &mut self,
        texture: Rc<Texture>,
        target: Destination,
        observer: &mut impl Observe,
    ) -> Result<Destination> {
        let buffer = match &target {
            Destination::Pages(host) => host.buffer(self.recording),
            Destination::Staging(staging) => staging.buffer(),
        };
        observer.measure(
            |t| &mut t.record,
            || -> Result<()> {
                self.slot.begin()?;
                let [width, height] = texture.size();
                // SAFETY: the texture image and the destination buffer were sized for `width` by `height`.
                unsafe {
                    self.record_texture_read(texture.image(self.recording), buffer, width, height);
                };
                Ok(())
            },
        )?;
        let submission = observer.submit(&mut self.slot);
        if let Err(error) = self.slot.wait() {
            // Keep both ends of the transfer alive even if the canvas is dropped.
            // SAFETY: `begin` released the previous holder once its work completed.
            unsafe { self.slot.hold_unfinished_read(Box::new((texture, target))) };
            observer.waited();
            return Err(error);
        }
        observer.waited();
        drop(submission?);
        Ok(target)
    }

    fn overlay_commits(&self, id: u32, layout: Layout, out: &mut [u8]) {
        let width = layout.size.0;
        let Some(commits) = self.commits.pending.get(&id) else {
            return;
        };

        for (index, pending) in commits.iter().enumerate() {
            let area = pending.area;
            if let Some(buffer) = layout.downscaled {
                let rows = resample::composed_rows(pending, &commits[index + 1..]);
                resample::overlay(area, &rows, buffer, layout.size, out);
                continue;
            }
            let row = area.width as usize * BYTES_PER_PIXEL;
            // SAFETY: the commit copy that wrote this staging has completed.
            let source = unsafe { pending.staging.dump_bytes() };

            for y in 0..area.height as usize {
                let dst =
                    ((area.y as usize + y) * width as usize + area.x as usize) * BYTES_PER_PIXEL;
                out[dst..dst + row].copy_from_slice(&source[y * row..(y + 1) * row]);
            }
        }
    }

    unsafe fn record_texture_read(&self, image: Handle, buffer: Handle, width: u32, height: u32) {
        let barrier = MemoryBarrier {
            src_access_mask: VK_ACCESS_TRANSFER_WRITE_BIT | VK_ACCESS_SHADER_READ_BIT,
            dst_access_mask: 0x800,
            ..Default::default()
        };

        let copy = region_copy(
            0,
            0,
            Area {
                x: 0,
                y: 0,
                width,
                height,
            },
        );

        let functions = &self.graphics.functions();

        // SAFETY: recorded outside a pass on the owning queue; the texture stays in
        // GENERAL, and the packed rectangle fills the readback buffer.
        unsafe {
            (functions.barrier)(
                self.slot.command(),
                VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
                VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
                0,
                1,
                &barrier,
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
            );
            (functions.download)(
                self.slot.command(),
                image,
                VK_IMAGE_LAYOUT_GENERAL,
                buffer,
                1,
                &copy,
            );
        }

        self.record_host_read_barrier();
    }
}
