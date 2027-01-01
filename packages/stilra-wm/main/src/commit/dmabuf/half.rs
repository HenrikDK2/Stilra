use super::Image;
use crate::{
    commit::dmabuf::{import::DmabufImportSurfaceOps as _, lease::DmabufLeaseStateOps as _},
    state::{PixelStorage, Surface},
};
use wayland_server::protocol::wl_buffer::WlBuffer;
use wm_core::layout::Rect;

/// `Surface` operations of this module.
pub(crate) trait DmabufHalfSurfaceOps {
    /// Shows `image`, `w` by `h` pixels of it, through the CPU path; `new_image` replaces
    /// every pixel. False when client memory is unreadable.
    fn import(&mut self, image: &Image, w: i32, h: i32, new_image: bool) -> bool;
}

impl DmabufHalfSurfaceOps for Surface {
    fn import(&mut self, image: &Image, w: i32, h: i32, new_image: bool) -> bool {
        if image.half_float() {
            return self.import_placeholder((w, h));
        }

        self.import_cpu(image, w, h, new_image)
    }
}

trait DmabufHalfSurfaceLocal {
    /// Eight-byte pixels have no CPU reader: the surface keeps a transparent
    /// ten-bit placeholder until the renderer samples the buffer.
    fn import_placeholder(&mut self, _: (i32, i32)) -> bool;
}

impl DmabufHalfSurfaceLocal for Surface {
    fn import_placeholder(&mut self, (w, h): (i32, i32)) -> bool {
        let stride = w as usize * 4;
        if self.image.pixels.len() != stride * h as usize {
            self.image.pixels = PixelStorage::new(stride * h as usize);
        }

        self.damage.clear();
        self.damage.add(Rect::new(0, 0, w, h));
        true
    }
}

/// `State` operations of this module.
pub(crate) trait DmabufHalfStateOps {
    /// Shows `pixels`, the renderer's ten-bit PQ copy (`gpu::dmabuf::pq_read`) of
    /// `buffer`, the half-float attachment surface `index` still shows, through the
    /// CPU path as a landed lease import does. A newer attachment drops them.
    fn land_half_float(
        &mut self,
        index: usize,
        buffer: &WlBuffer,
        pixels: &[u8],
        white: f32,
        captured: impl FnOnce(&mut Self, usize),
    );

    fn land_half_float_with(
        &mut self,
        index: usize,
        buffer: &WlBuffer,
        pixels: &[u8],
        white: f32,
        captured: impl FnOnce(&mut Self, usize),
        on_reread: impl FnOnce(&mut Self, usize),
    );
}

impl DmabufHalfStateOps for crate::state::State {
    #[inline]
    fn land_half_float(
        &mut self,
        index: usize,
        buffer: &WlBuffer,
        pixels: &[u8],
        white: f32,
        captured: impl FnOnce(&mut Self, usize),
    ) {
        self.land_half_float_with(index, buffer, pixels, white, captured, |state, index| {
            crate::commit::dmabuf::sampled::half_float::reread_half_float(state, index);
        });
    }

    fn land_half_float_with(
        &mut self,
        index: usize,
        buffer: &WlBuffer,
        pixels: &[u8],
        white: f32,
        captured: impl FnOnce(&mut Self, usize),
        on_reread: impl FnOnce(&mut Self, usize),
    ) {
        let surface = &mut self.surfaces[index];

        if surface.dma.current.as_ref() != Some(buffer) {
            return;
        }

        if surface.image.pixels.len() != pixels.len() {
            surface.image.pixels = PixelStorage::new(pixels.len());
        }

        surface.image.pixels.copy_from_slice(pixels);
        surface.image.solid_rows.clear();

        let read_white = if crate::commit::dmabuf::sampled::half_float::relative_half_float(surface)
        {
            crate::render::hdr_surface::ReadWhite::Baked(white)
        } else {
            crate::render::hdr_surface::ReadWhite::Clear
        };

        self.apply_restored(
            index,
            buffer,
            read_white,
            |_, surface, w, h, _| {
                surface.dma.replace_placeholder(false);
                surface.damage.add(Rect::new(0, 0, w, h));
                true
            },
            captured,
        );

        let current_white = crate::render::hdr_surface::shadow_white(self, &self.surfaces[index]);
        let surface = &self.surfaces[index];
        if surface.dma.current.as_ref() == Some(buffer)
            && (surface.rect.is_some() || surface.visual.is_some())
            && surface
                .image
                .hdr
                .as_ref()
                .is_some_and(|hdr| !hdr.is_gpu() && hdr.read_white_mismatch(current_white))
        {
            on_reread(self, index);
        }
    }
}
