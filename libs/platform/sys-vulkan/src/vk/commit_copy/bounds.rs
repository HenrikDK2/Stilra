//! Source coordinates for queued commits and destination checks before upload.
use super::{Area, BYTES_PER_PIXEL, Canvas, Error, ErrorKind, Pending, Result};
use crate::vk::texture::Texture;

impl Canvas {
    pub(in crate::vk) fn commit_rect_bytes(&self, id: u32, rect: Area) -> Result<usize> {
        self.textures
            .get(&id)
            .ok_or_else(|| Error::new(ErrorKind::NotFound, "unknown texture"))?
            .commit_bytes(rect)
    }
}

impl Texture {
    /// The texture at this ID may have changed since staging was reserved.
    pub(super) fn check_commits(&self, pending: &[Pending]) -> Result<()> {
        for copy in pending {
            self.commit_bytes(copy.area)?;
        }
        Ok(())
    }

    fn commit_bytes(&self, rect: Area) -> Result<usize> {
        if self.pixel_bytes != BYTES_PER_PIXEL {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "commit texture format is not 4-byte BGRA",
            ));
        }

        // Queued SHM damage is always in client buffer coordinates. A
        // downscale draws it through a temporary source, possibly windowed.
        let (tex_w, tex_h) = self.downscaled().unwrap_or_else(|| self.logical_size());
        let x_end = i64::from(rect.x) + i64::from(rect.width);
        let y_end = i64::from(rect.y) + i64::from(rect.height);
        if rect.x < 0
            || rect.y < 0
            || rect.width == 0
            || rect.height == 0
            || x_end > i64::from(tex_w)
            || y_end > i64::from(tex_h)
        {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "commit rect out of texture bounds",
            ));
        }

        (rect.width as usize)
            .checked_mul(rect.height as usize)
            .and_then(|pixels| pixels.checked_mul(BYTES_PER_PIXEL))
            .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "commit byte size overflow"))
    }
}
