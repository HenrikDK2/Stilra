//! Source coordinates for queued commits and destination checks before upload.
use super::{Area, Canvas, Error, ErrorKind, Result};

/// `Canvas` methods of this module.
pub trait CanvasBounds {
    fn commit_rect_bytes(&self, id: u32, rect: Area) -> Result<usize>;
}

impl CanvasBounds for Canvas {
    #[inline]
    fn commit_rect_bytes(&self, id: u32, rect: Area) -> Result<usize> {
        self.textures
            .get(&id)
            .ok_or_else(|| Error::new(ErrorKind::NotFound, "unknown texture"))?
            .commit_bytes(rect)
    }
}
