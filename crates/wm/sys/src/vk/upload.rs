use super::canvas::{Area, Canvas, Paint};
use super::ffi::*;
use super::staging::Staging;
use super::texture::Texture;
use std::io::{Error, Result};

/// Write cursor wraps only after the previous submission completes.
#[derive(Default)]
pub(super) struct UploadRing {
    chunks: Vec<(Staging, usize)>,
    index: usize,
}

impl UploadRing {
    pub fn rewind(&mut self) {
        for (_, used) in &mut self.chunks {
            *used = 0;
        }
        self.index = 0;
    }
}

pub struct Uploads<'a> {
    pub(super) canvas: &'a mut Canvas,
}

impl Uploads<'_> {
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
        let c = &mut self.canvas;
        if c.textures
            .get(&id)
            .is_some_and(|t| t.dimensions == (width, height, alpha))
        {
            return Ok(false);
        }
        if c.textures.contains_key(&id) {
            // Callers prepare each texture once per frame. Keep replaced objects alive through submission.
            c.retired.push(c.textures.remove(&id).unwrap());
        }
        let texture = Texture::new(c.target.graphics.clone(), width, height, alpha)?;
        texture.barrier(c.slot.command, true, false);
        c.created.push(id);
        c.textures.insert(id, texture);
        Ok(true)
    }

    pub fn write(
        &mut self,
        id: u32,
        rect: Area,
        pixels: &[u8],
        solid_rows: &[Option<[u8; 4]>],
    ) -> Result<()> {
        let c = &mut self.canvas;
        let texture = c
            .textures
            .get(&id)
            .ok_or_else(|| Error::other("unknown texture"))?;
        let (width, height, _) = texture.dimensions;
        if rect.x < 0
            || rect.y < 0
            || rect.width == 0
            || rect.height == 0
            || rect.width > width.saturating_sub(rect.x as u32)
            || rect.height > height.saturating_sub(rect.y as u32)
            || pixels.len() < width as usize * height as usize * 4
        {
            return Err(Error::other("invalid texture upload region"));
        }
        let row = rect.width as usize * 4;
        let size = row * rect.height as usize;
        let ring = &mut c.uploads;
        while let Some((chunk, used)) = ring.chunks.get_mut(ring.index) {
            if chunk.len() - *used >= size {
                break;
            }
            ring.index += 1;
        }
        if ring.index == ring.chunks.len() {
            let capacity = size.next_power_of_two().max(64 * 1024);
            ring.chunks
                .push((Staging::new(c.target.graphics.clone(), capacity, 1)?, 0));
        }
        let (chunk, used) = &mut ring.chunks[ring.index];
        let offset = *used;
        *used += size;
        let start = (rect.y as usize * width as usize + rect.x as usize) * 4;
        for (i, src) in pixels[start..]
            .chunks(width as usize * 4)
            .take(rect.height as usize)
            .enumerate()
        {
            let solid = solid_rows.get(rect.y as usize + i).copied().flatten();
            chunk.write_row(offset + i * row, &src[..row], solid);
        }
        let copy = BufferImageCopy {
            buffer_offset: offset as u64,
            image_subresource: ImageSubresourceLayers {
                aspect_mask: 1,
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
        };
        texture.barrier(c.slot.command, false, false);
        // SAFETY: source span and destination image region validated above. Slot retains both objects.
        unsafe {
            (c.target.graphics.functions.upload)(
                c.slot.command,
                chunk.buffer,
                texture.image,
                1,
                1,
                &copy,
            )
        };
        texture.barrier(c.slot.command, false, true);
        Ok(())
    }
}

impl<'a> Uploads<'a> {
    pub fn paint(self) -> Paint<'a> {
        self.canvas.begin_pass()
    }
}
