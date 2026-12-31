use super::canvas::{Area, Canvas, Paint};
use super::constants::{
    VK_ACCESS_SHADER_READ_BIT, VK_ACCESS_TRANSFER_WRITE_BIT, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
    VK_PIPELINE_STAGE_TRANSFER_BIT,
};
use super::ffi::*;
use super::texture::Texture;

use super::Format;
use super::upload_region::{region_copy, upload_region_valid};

use std::io::{Error, Result};
use std::ptr::null;
use std::rc::Rc;

/// Texture pixels are 4-byte BGRA or ARGB words.
const BYTES_PER_PIXEL: usize = 4;

/// Bound the packed-copy path to small uploads; larger uploads copy row by row.
const MAX_PACKED_UPLOAD_BYTES: usize = 2 * 1024 * 1024;

/// `VK_IMAGE_LAYOUT_GENERAL`: textures stay in this layout after creation.
const IMAGE_LAYOUT_GENERAL: u32 = 1;

impl Canvas {
    /// Whether upload or effect scratch storage exceeds the retained budget.
    #[inline]
    pub fn has_transient_uploads(&self) -> bool {
        self.uploads.has_transient_chunks()
            || self.commits.holds_idle()
            || self.effects.has_pooled()
    }

    /// After reaping the frame, use the short deadline only for storage a trim
    /// can release. Commit spares have their own, longer reuse window.
    #[inline]
    pub fn idle_upload_deadline(&self, short: u64) -> Option<u64> {
        if self.uploads.has_transient_chunks() || self.effects.has_pooled() {
            return Some(short);
        }

        self.commits.idle_deadline(short)
    }

    /// Release excess staging and idle effect images once the queue has finished
    /// using them. `Some(ns)` asks for another call that much later: the queue is
    /// busy, or a commit spare is still inside its retention.
    pub fn trim_idle_uploads(&mut self, retry_ns: u64) -> Result<Option<u64>> {
        if !self.slot.ready()? {
            return Ok(Some(retry_ns));
        }

        // SAFETY: the slot is ready, so no frame uses the ring or the pool.
        unsafe {
            self.uploads.trim_completed();
            self.commits.complete();
        }
        // PERF: P-effect-idle — release pooled Vulkan effect images when idle at 0 FPS
        // after GPU completion (`slot.ready()?`); see effect_pool_tests & staging tests.
        self.effects.release_all_pooled();

        // SAFETY: as above.
        Ok(unsafe { self.commits.trim(stilra_sys::time::monotonic_ns()) })
    }

    /// After a KMS flip or headless completion, unmap one stale upload chunk
    /// that neither the previous nor the submitted frame needs.
    #[inline]
    pub fn release_unused_upload(&mut self) {
        // SAFETY: chunks expire only after `rewind`, which follows the previous frame.
        unsafe { self.uploads.release_unused() };
    }

    /// Makes this frame's texture copies visible to the passes after it.
    /// Every pass begin calls it, so uploads cost one barrier per frame
    /// instead of two per copied rectangle.
    pub fn flush_uploads(&self) {
        self.uploads.sampled.set(true);

        if self.uploads.unflushed.replace(false) {
            self.memory_barrier(
                VK_PIPELINE_STAGE_TRANSFER_BIT,
                VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                VK_ACCESS_TRANSFER_WRITE_BIT,
                VK_ACCESS_SHADER_READ_BIT,
            );
        }
    }

    /// Orders a texture copy after this frame's earlier passes, which may read
    /// the texture. The previous submission completed before
    /// `Canvas::uploads`, so the first copies of a frame need no barrier.
    pub fn before_upload(&self) {
        if self.uploads.sampled.replace(false) {
            self.memory_barrier(
                VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                VK_PIPELINE_STAGE_TRANSFER_BIT,
                VK_ACCESS_SHADER_READ_BIT,
                VK_ACCESS_TRANSFER_WRITE_BIT,
            );
        }

        self.uploads.unflushed.set(true);
    }

    /// Keep a later copy from racing a preceding write to the same texture.
    #[inline]
    pub fn order_upload_writes(&self) {
        self.memory_barrier(
            VK_PIPELINE_STAGE_TRANSFER_BIT,
            VK_PIPELINE_STAGE_TRANSFER_BIT,
            VK_ACCESS_TRANSFER_WRITE_BIT,
            VK_ACCESS_TRANSFER_WRITE_BIT,
        );
    }

    /// Records a global memory barrier between `src_stage` and `dst_stage`.
    fn memory_barrier(
        &self,
        src_stage: u32,
        dst_stage: u32,
        src_access_mask: u32,
        dst_access_mask: u32,
    ) {
        let barrier = MemoryBarrier {
            src_access_mask,
            dst_access_mask,
            ..Default::default()
        };

        // SAFETY: recorded outside render passes on the owning graphics queue;
        // one memory barrier and no buffer or image barriers.
        unsafe {
            (self.graphics.functions().barrier)(
                self.slot.command(),
                src_stage,
                dst_stage,
                0,
                1,
                &barrier,
                0,
                null(),
                0,
                null(),
            )
        };
    }
}

/// Upload phase of a canvas frame: create textures and record their pixel copies.
pub struct Uploads<'a> {
    pub canvas: &'a mut Canvas,
}

impl Uploads<'_> {
    /// Orders a copy after an earlier transfer that may update the same texels.
    #[inline]
    pub fn order_upload_writes(&self) {
        self.canvas.order_upload_writes();
    }

    /// Uploads a cube for an output calibration pass if its profile changed.
    pub fn color_cube(
        &mut self,
        id: u32,
        side: u32,
        texels: &[[f32; 4]],
        changed: bool,
    ) -> Result<()> {
        let width = side
            .checked_mul(side)
            .ok_or_else(|| Error::other("color cube dimensions overflow"))?;

        if side < 2 || u64::from(width) * u64::from(side) != texels.len() as u64 {
            return Err(Error::other("invalid color cube texel count"));
        }

        if self.texture_as(id, width, side, true, Format::Rgba32Float)? || changed {
            // SAFETY: Each RGBA32F texel is four initialized f32 values, and
            // the byte view shares the lifetime and extent of the input slice.
            let bytes = unsafe {
                std::slice::from_raw_parts(texels.as_ptr().cast(), std::mem::size_of_val(texels))
            };

            self.write(
                id,
                Area {
                    x: 0,
                    y: 0,
                    width,
                    height: side,
                },
                bytes,
                &[],
            )?;
        }

        Ok(())
    }

    /// Drops resources rejected by `keep`, retiring those the current recording uses.
    pub fn retain(&mut self, keep: impl Fn(u32) -> bool) {
        let recording = self.canvas.recording;
        self.canvas.retired.extend(
            self.canvas
                .textures
                .extract_if(|id, _| !keep(*id))
                .map(|(_, texture)| texture)
                .filter(|texture| texture.recorded(recording)),
        );
        self.canvas.retired_pixels.extend(
            self.canvas
                .pixels
                .extract_if(|id, _| !keep(*id))
                .map(|(_, pixels)| pixels)
                .filter(|pixels| pixels.recorded(recording)),
        );
        self.canvas.retire_orphaned_pixels();
        self.canvas.commits.retain(&keep);
    }

    /// Returns true if the caller must upload the entire surface.
    #[inline]
    pub fn texture(&mut self, id: u32, width: u32, height: u32, alpha: bool) -> Result<bool> {
        self.texture_as(id, width, height, alpha, Format::AR24)
    }

    /// Like `texture`, with texels of `format`.
    #[inline]
    pub fn texture_as(
        &mut self,
        id: u32,
        width: u32,
        height: u32,
        alpha: bool,
        format: Format,
    ) -> Result<bool> {
        self.configure_texture(id, [width, height], alpha, format, false)
    }

    /// Like `texture`, but interpolates adjacent texels when drawn at another size.
    #[inline]
    pub fn linear_texture(
        &mut self,
        id: u32,
        width: u32,
        height: u32,
        alpha: bool,
    ) -> Result<bool> {
        self.configure_texture(id, [width, height], alpha, Format::AR24, true)
    }

    fn configure_texture(
        &mut self,
        id: u32,
        [width, height]: [u32; 2],
        alpha: bool,
        format: Format,
        linear: bool,
    ) -> Result<bool> {
        let canvas = &mut self.canvas;
        let same = |texture: &Rc<Texture>| {
            texture.size() == [width, height]
                && texture.has_alpha() == alpha
                && texture.format() == format.raw()
                && texture.linear() == linear
                && texture.downscaled().is_none()
        };

        if canvas.textures.get(&id).is_some_and(same) {
            return Ok(false);
        }

        canvas.remove_texture(id);
        canvas.dmabufs.forget_sampled(id);

        let graphics = canvas.graphics.clone();
        let texture = Texture::new(graphics, width, height, alpha, format, linear)?;
        // SAFETY: the slot's command buffer is recording and no render pass is open.
        unsafe { texture.initialize(canvas.slot.command(), canvas.recording) };
        canvas.created.push(id);
        canvas.textures.insert(id, Rc::new(texture));

        Ok(true)
    }

    /// Records a copy of `rect` from `pixels`, a full texture image with tightly packed
    /// rows. Rows with a `solid_rows` color are filled with it instead of copied.
    #[inline]
    pub fn write(
        &mut self,
        id: u32,
        rect: Area,
        pixels: &[u8],
        solid_rows: &[Option<[u8; 4]>],
    ) -> Result<()> {
        self.write_strided(id, rect, pixels, None, solid_rows)
    }

    /// Like `write`, with `pixels` rows `stride` bytes apart, such as a client
    /// buffer mapping; `None` means tightly packed. The last row may end at its
    /// last pixel.
    pub fn write_strided(
        &mut self,
        id: u32,
        rect: Area,
        pixels: &[u8],
        stride: Option<usize>,
        solid_rows: &[Option<[u8; 4]>],
    ) -> Result<()> {
        let canvas = &mut self.canvas;
        let texture = canvas
            .textures
            .get(&id)
            .ok_or_else(|| Error::other("unknown texture"))?;
        let (width, height) = texture.logical_size();

        let pixel_bytes = texture.pixel_bytes();
        let stride = stride.unwrap_or(width as usize * pixel_bytes);

        if !upload_region_valid(rect, (width, height), pixels, stride, pixel_bytes) {
            return Err(Error::other("invalid texture upload region"));
        }

        // Copies wait only for passes recorded earlier in this frame.
        canvas.before_upload();

        let row = rect.width as usize * pixel_bytes;
        let size = row * rect.height as usize;
        let ring = &mut canvas.uploads;
        // SAFETY: the chunk is only written below, never moved.
        let (chunk, offset, grew) = unsafe { ring.reserve(&canvas.graphics, size, pixel_bytes) }?;
        // A hit fits an existing chunk; a miss had to allocate one.
        canvas.commits.stats.written(id, size, !grew);

        let y = rect.y as usize;
        let height = rect.height as usize;
        let start = y * stride + rect.x as usize * pixel_bytes;
        let solids = if pixel_bytes == BYTES_PER_PIXEL {
            solid_rows.get(y..).unwrap_or_default()
        } else {
            &[]
        };

        if size <= MAX_PACKED_UPLOAD_BYTES && row == stride && solids.is_empty() {
            // SAFETY: reserved for this recording, not submitted yet.
            unsafe { chunk.write_pixels(offset, &pixels[start..start + size], None) };
        } else {
            for (row_index, source_row) in pixels[start..].chunks(stride).take(height).enumerate() {
                let solid = solids.get(row_index).copied().flatten();
                // SAFETY: as above.
                unsafe { chunk.write_pixels(offset + row_index * row, &source_row[..row], solid) };
            }
        }

        let Some(copy) = texture.place(region_copy(offset as u64, 0, rect)) else {
            return Ok(());
        };

        // SAFETY: both regions are in bounds. Slot retains source and destination.
        unsafe {
            (canvas.graphics.functions().upload)(
                canvas.slot.command(),
                chunk.buffer(),
                texture.image(canvas.recording),
                IMAGE_LAYOUT_GENERAL,
                1,
                &copy,
            )
        };

        Ok(())
    }
}

impl<'a> Uploads<'a> {
    /// Read-only access to the owning canvas (e.g., to re-import an evicted DMA-BUF).
    #[inline]
    pub fn canvas(&self) -> &Canvas {
        self.canvas
    }

    /// Ends the upload phase and begins the draw pass.
    #[inline]
    pub fn paint(self) -> Result<Paint<'a>> {
        self.canvas.sdr = None;
        self.canvas.begin_pass()
    }
}

impl Uploads<'_> {
    /// Staged bytes, frame-staging pool hit/miss and pinned bytes of this frame's
    /// composition-time writes to texture `id`, since the last call.
    #[inline]
    pub fn write_stats_take(&mut self, id: u32) -> super::CommitStats {
        self.canvas.commits.stats.take_frame(id)
    }
}
