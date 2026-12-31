//! Destination checks of queued commits against a texture.
use super::super::Area;
use super::super::commit_pool::Pending;
use super::Texture;
use std::io::{Error, ErrorKind, Result};

/// Bytes of one BGRA texel, the only format commits copy.
pub(crate) const BYTES_PER_PIXEL: usize = 4;

impl Texture {
    /// The texture at this ID may have changed since staging was reserved.
    pub fn check_commits(&self, pending: &[Pending]) -> Result<()> {
        for copy in pending {
            self.commit_bytes(copy.area)?;
        }
        Ok(())
    }

    pub fn commit_bytes(&self, rect: Area) -> Result<usize> {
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
