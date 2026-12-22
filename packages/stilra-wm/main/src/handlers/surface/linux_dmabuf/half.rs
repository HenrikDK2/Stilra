use super::Image;
use crate::state::{PixelStorage, Surface};
use wayland_server::protocol::wl_buffer::WlBuffer;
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
        if surface.image.pixels.len() != stride * h as usize {
            surface.image.pixels = PixelStorage::new(stride * h as usize);
        }

        surface.damage.clear();
        surface.damage.add(Rect::new(0, 0, w, h));
        true
    }
}

impl crate::state::State {
    /// Shows `pixels`, the renderer's ten-bit PQ copy (`gpu::dmabuf::pq_read`) of
    /// `buffer`, the half-float attachment surface `index` still shows, through the
    /// CPU path as a landed lease import does. A newer attachment drops them.
    pub(crate) fn land_half_float(&mut self, index: usize, buffer: &WlBuffer, pixels: &[u8]) {
        let surface = &mut self.surfaces[index];

        if surface.dma.current.as_ref() != Some(buffer) {
            return;
        }

        if surface.image.pixels.len() != pixels.len() {
            surface.image.pixels = PixelStorage::new(pixels.len());
        }

        surface.image.pixels.copy_from_slice(pixels);
        surface.image.solid_rows.clear();

        self.apply_restored(index, buffer, |_, surface, w, h, _| {
            surface.dma.replace_placeholder(false);
            surface.damage.add(Rect::new(0, 0, w, h));
            true
        });
    }
}
