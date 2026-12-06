use super::canvas::{Area, Canvas, Paint};
use super::ffi::*;
use super::staging::Staging;
use super::texture::{
    Texture, VK_ACCESS_SHADER_READ_BIT, VK_ACCESS_TRANSFER_WRITE_BIT,
    VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT,
};

use super::{Format, QuadPipelines};

use std::cell::Cell;
use std::io::{Error, Result};
use std::ptr::null;
use std::rc::Rc;

/// Texture pixels are 4-byte BGRA or ARGB words.
const BYTES_PER_PIXEL: usize = 4;

/// Smallest staging chunk; larger uploads round up to a power of two.
const MIN_CHUNK_SIZE: usize = 64 * 1024;

/// `VK_BUFFER_USAGE_TRANSFER_SRC_BIT`.
const BUFFER_USAGE_TRANSFER_SRC: u32 = 0x1;

/// `VK_IMAGE_ASPECT_COLOR_BIT`.
const IMAGE_ASPECT_COLOR: u32 = 0x1;

/// `VK_IMAGE_LAYOUT_GENERAL`: textures stay in this layout after creation.
const IMAGE_LAYOUT_GENERAL: u32 = 1;

/// One persistent staging buffer and the bytes reserved in it this frame.
struct Chunk {
    staging: Staging,
    used: usize,
}

/// Write cursor wraps only after the previous submission completes.
#[derive(Default)]
pub(super) struct UploadRing {
    chunks: Vec<Chunk>,
    /// First chunk that may still have room; earlier chunks are full this frame.
    index: usize,
    /// Copies were recorded since the last `Canvas::flush_uploads`.
    unflushed: Cell<bool>,
    /// A pass that may sample textures was recorded this frame.
    sampled: Cell<bool>,
}

impl UploadRing {
    pub(super) fn capacity_bytes(&self) -> usize {
        self.chunks.iter().map(|chunk| chunk.staging.len()).sum()
    }

    /// Empties every chunk for the next frame. Call only after the previous
    /// submission completed.
    pub fn rewind(&mut self) {
        for chunk in &mut self.chunks {
            chunk.used = 0;
        }

        self.index = 0;
        self.unflushed.set(false);
        self.sampled.set(false);
    }

    /// Reserves `size` bytes in the first chunk with room at or after the cursor,
    /// appending a new chunk when none fits. Returns the chunk and the reserved offset.
    fn reserve(
        &mut self,
        graphics: &Rc<QuadPipelines>,
        size: usize,
        alignment: usize,
    ) -> Result<(&mut Staging, usize)> {
        while let Some(chunk) = self.chunks.get_mut(self.index) {
            if chunk.staging.len() - chunk.used.next_multiple_of(alignment) >= size {
                break;
            }

            self.index += 1;
        }

        if self.index == self.chunks.len() {
            let capacity = size.next_power_of_two().max(MIN_CHUNK_SIZE);
            let staging = Staging::new(graphics.clone(), capacity, BUFFER_USAGE_TRANSFER_SRC)?;
            self.chunks.push(Chunk { staging, used: 0 });
        }

        let chunk = &mut self.chunks[self.index];
        let offset = chunk.used.next_multiple_of(alignment);
        chunk.used = offset + size;
        Ok((&mut chunk.staging, offset))
    }
}

impl Canvas {
    /// Makes this frame's texture copies visible to the passes after it.
    /// Every pass begin calls it, so uploads cost one barrier per frame
    /// instead of two per copied rectangle.
    pub(super) fn flush_uploads(&self) {
        self.uploads.sampled.set(true);

        if self.uploads.unflushed.replace(false) {
            self.memory_barrier(
                VK_PIPELINE_STAGE_TRANSFER_BIT,
                VK_ACCESS_TRANSFER_WRITE_BIT,
                VK_ACCESS_SHADER_READ_BIT,
            );
        }
    }

    /// Orders a texture copy after this frame's earlier passes, which may read
    /// the texture. The previous submission completed before
    /// `Canvas::uploads`, so the first copies of a frame need no barrier.
    fn before_upload(&self) {
        if self.uploads.sampled.replace(false) {
            self.memory_barrier(
                VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
                VK_ACCESS_SHADER_READ_BIT,
                VK_ACCESS_TRANSFER_WRITE_BIT,
            );
        }

        self.uploads.unflushed.set(true);
    }

    /// Records a global memory barrier from `src_stage` to every later command.
    fn memory_barrier(&self, src_stage: u32, src_access_mask: u32, dst_access_mask: u32) {
        let barrier = MemoryBarrier {
            src_access_mask,
            dst_access_mask,
            ..Default::default()
        };

        // SAFETY: recorded outside render passes on the owning graphics queue;
        // one memory barrier and no buffer or image barriers.
        unsafe {
            (self.target.graphics.functions.barrier)(
                self.slot.command,
                src_stage,
                VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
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

/// Checks that `rect` is nonempty and inside a `width` x `height` texture, and that
/// `pixels` holds the whole texture.
fn upload_region_valid(
    rect: Area,
    width: u32,
    height: u32,
    pixels: &[u8],
    pixel_bytes: usize,
) -> bool {
    rect.x >= 0
        && rect.y >= 0
        && rect.width != 0
        && rect.height != 0
        && rect.width <= width.saturating_sub(rect.x as u32)
        && rect.height <= height.saturating_sub(rect.y as u32)
        && pixels.len() >= width as usize * height as usize * pixel_bytes
}

/// Copy of tightly packed `rect` rows at `buffer_offset` into the same texture region.
fn region_copy(buffer_offset: usize, rect: Area) -> BufferImageCopy {
    BufferImageCopy {
        buffer_offset: buffer_offset as u64,
        image_subresource: ImageSubresourceLayers {
            aspect_mask: IMAGE_ASPECT_COLOR,
            layer_count: 1,
            ..Default::default()
        },
        image_offset: Offset3D {
            x: rect.x,
            y: rect.y,
            z: 0,
        },
        image_extent: Extent3D {
            width: rect.width,
            height: rect.height,
            depth: 1,
        },
        ..Default::default()
    }
}

/// Upload phase of a canvas frame: create textures and record their pixel copies.
pub struct Uploads<'a> {
    pub(super) canvas: &'a mut Canvas,
}

impl Uploads<'_> {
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

        if side == 0 || u64::from(width) * u64::from(side) != texels.len() as u64 {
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

    /// Moves textures whose id `keep` rejects to the retired list, since recorded
    /// commands may still reference them.
    pub fn retain(&mut self, keep: impl Fn(u32) -> bool) {
        self.canvas.retired.extend(
            self.canvas
                .textures
                .extract_if(|id, _| !keep(*id))
                .map(|(_, texture)| texture),
        );
    }

    /// Returns true if the caller must upload the entire surface.
    pub fn texture(&mut self, id: u32, width: u32, height: u32, alpha: bool) -> Result<bool> {
        self.texture_as(id, width, height, alpha, Format::AR24)
    }

    /// Like `texture`, with texels of `format`.
    pub fn texture_as(
        &mut self,
        id: u32,
        width: u32,
        height: u32,
        alpha: bool,
        format: Format,
    ) -> Result<bool> {
        self.configure_texture(id, (width, height), alpha, format, false)
    }

    /// Like `texture`, but interpolates adjacent texels when drawn at another size.
    pub fn linear_texture(
        &mut self,
        id: u32,
        width: u32,
        height: u32,
        alpha: bool,
    ) -> Result<bool> {
        self.configure_texture(id, (width, height), alpha, Format::AR24, true)
    }

    fn configure_texture(
        &mut self,
        id: u32,
        (width, height): (u32, u32),
        alpha: bool,
        format: Format,
        linear: bool,
    ) -> Result<bool> {
        let canvas = &mut self.canvas;
        let same = |texture: &Texture| {
            texture.dimensions == (width, height, alpha)
                && texture.format == format.raw()
                && texture.linear == linear
        };

        if canvas.textures.get(&id).is_some_and(same) {
            return Ok(false);
        }

        if canvas.textures.contains_key(&id) {
            // Recorded commands may still reference the replaced texture.
            canvas.retired.push(canvas.textures.remove(&id).unwrap());
        }

        let graphics = canvas.target.graphics.clone();
        let texture = Texture::new(graphics, width, height, alpha, format, linear)?;
        texture.initialize(canvas.slot.command);
        canvas.created.push(id);
        canvas.textures.insert(id, texture);

        Ok(true)
    }

    /// Records a copy of `rect` from `pixels`, a full texture image with tightly packed
    /// rows. Rows with a `solid_rows` color are filled with it instead of copied.
    pub fn write(
        &mut self,
        id: u32,
        rect: Area,
        pixels: &[u8],
        solid_rows: &[Option<[u8; 4]>],
    ) -> Result<()> {
        let canvas = &mut self.canvas;
        let texture = canvas
            .textures
            .get(&id)
            .ok_or_else(|| Error::other("unknown texture"))?;
        let (width, height, _) = texture.dimensions;

        let pixel_bytes = texture.pixel_bytes;

        if !upload_region_valid(rect, width, height, pixels, pixel_bytes) {
            return Err(Error::other("invalid texture upload region"));
        }

        // Copies wait only for passes recorded earlier in this frame.
        canvas.before_upload();

        let row = rect.width as usize * pixel_bytes;
        let size = row * rect.height as usize;
        let (chunk, offset) = canvas
            .uploads
            .reserve(&canvas.target.graphics, size, pixel_bytes)?;

        let start = (rect.y as usize * width as usize + rect.x as usize) * pixel_bytes;

        for (row_index, source_row) in pixels[start..]
            .chunks(width as usize * pixel_bytes)
            .take(rect.height as usize)
            .enumerate()
        {
            let solid = if pixel_bytes == BYTES_PER_PIXEL {
                solid_rows
                    .get(rect.y as usize + row_index)
                    .copied()
                    .flatten()
            } else {
                None
            };
            chunk.write_row(offset + row_index * row, &source_row[..row], solid);
        }

        let copy = region_copy(offset, rect);

        // SAFETY: both regions are in bounds. Slot retains source and destination.
        unsafe {
            (canvas.target.graphics.functions.upload)(
                canvas.slot.command,
                chunk.buffer,
                texture.image,
                IMAGE_LAYOUT_GENERAL,
                1,
                &copy,
            )
        };

        Ok(())
    }
}

impl<'a> Uploads<'a> {
    /// Ends the upload phase and begins the draw pass.
    pub fn paint(self) -> Paint<'a> {
        self.canvas.sdr = None;
        self.canvas.begin_pass()
    }
}
