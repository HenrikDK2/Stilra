use super::Image;
use crate::state::{PixelStorage, Surface};
use wm_core::layout::Rect;

impl Image {
    pub(crate) fn import(&self, surface: &mut Surface, w: i32, h: i32, new_image: bool) -> bool {
        if self.half_float() {
            return self.import_placeholder(surface, (w, h));
        }

        self.import_cpu(surface, w, h, new_image)
    }

    /// Eight-byte pixels have no CPU reader: the surface keeps a transparent
    /// ten-bit placeholder until the renderer samples the buffer.
    fn import_placeholder(&self, surface: &mut Surface, (w, h): (i32, i32)) -> bool {
        let stride = w as usize * 4;
        if surface.pixels.len() != stride * h as usize {
            surface.pixels = PixelStorage::new(stride * h as usize);
        }

        surface.damage.clear();
        surface.damage.add(Rect::new(0, 0, w, h));
        true
    }
}
