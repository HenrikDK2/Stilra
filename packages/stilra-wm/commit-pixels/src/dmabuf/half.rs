use crate::dmabuf::lease::DmabufLeaseStateOps as _;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wm_core_api::layout::Rect;
use wm_core_api::pixels::PixelStorage;
use wm_state::Surface;

pub trait DmabufHalfSurfaceOps {
    /// Eight-byte pixels have no CPU reader: the surface keeps a transparent
    /// ten-bit placeholder until the renderer samples the buffer.
    fn import_placeholder(&mut self, _: (i32, i32)) -> bool;
}

impl DmabufHalfSurfaceOps for Surface {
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
pub trait DmabufHalfStateOps {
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

    /// [`Self::land_half_float`] with both hooks: capture intake and reread.
    fn land_half_float_with(
        &mut self,
        index: usize,
        buffer: &WlBuffer,
        pixels: &[u8],
        white: f32,
        hooks: (impl FnOnce(&mut Self, usize), impl FnOnce(&mut Self, usize)),
    );
}

impl DmabufHalfStateOps for wm_state::State {
    #[inline]
    fn land_half_float(
        &mut self,
        index: usize,
        buffer: &WlBuffer,
        pixels: &[u8],
        white: f32,
        captured: impl FnOnce(&mut Self, usize),
    ) {
        let reread = |state: &mut Self, index| {
            crate::dmabuf::half_float::reread_half_float(state, index);
        };
        self.land_half_float_with(index, buffer, pixels, white, (captured, reread));
    }

    fn land_half_float_with(
        &mut self,
        index: usize,
        buffer: &WlBuffer,
        pixels: &[u8],
        white: f32,
        (captured, on_reread): (impl FnOnce(&mut Self, usize), impl FnOnce(&mut Self, usize)),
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

        let read_white = if crate::dmabuf::half_float::relative_half_float(surface) {
            wm_commit_model::hdr_image::ReadWhite::Baked(white)
        } else {
            wm_commit_model::hdr_image::ReadWhite::Clear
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

        let current_white = wm_scene::pixels::shadow_white(self, &self.surfaces[index]);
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
