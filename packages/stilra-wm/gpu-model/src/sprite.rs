//! The texture and last drawn rectangle of the pointer sprite on HDR outputs.

use std::io::Result;
use stilra_sys_vulkan_canvas::{Format, Uploads};
use wm_core_api::layout::Rect;
use wm_gpu::area;
use wm_input::cursor::Cursor;

/// Texture id of the sprite; below the overview chrome, above surface ids.
pub const TEXTURE: u32 = u32::MAX - 5;

#[derive(Default)]
pub struct Sprite {
    /// Visible sprite rectangle of the last drawn frame.
    pub drawn: Option<Rect>,
    /// Cursor generation the texture holds.
    pub uploaded: Option<u64>,
}

impl Sprite {
    /// Uploads the pointer image while the light pass draws it.
    #[inline]
    pub fn upload(&mut self, cursor: &Cursor, uploads: &mut Uploads<'_>) -> Result<()> {
        if cursor.pass.is_none() {
            self.uploaded = None;

            return Ok(());
        }

        let image = cursor.image();
        let generation = cursor.generation();
        let fresh = uploads.texture_as(TEXTURE, image.width, image.height, true, Format::AR24)?;

        if fresh || self.uploaded != Some(generation) {
            let mut bytes = Vec::with_capacity(image.pixels.len() * 4);
            for pixel in &image.pixels {
                bytes.extend_from_slice(&pixel.to_le_bytes());
            }
            let bounds = Rect::new(0, 0, image.width as i32, image.height as i32);
            uploads.write(TEXTURE, area(bounds), &bytes, &[])?;
            self.uploaded = Some(generation);
        }

        Ok(())
    }
}
