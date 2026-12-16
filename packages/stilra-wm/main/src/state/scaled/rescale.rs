use super::{Rect, State};

impl State {
    /// After a surface scale change: rebuilds the shown image of surface
    /// `index` from its buffer-size pixels at the new physical size.
    /// Surfaces without CPU pixels catch up on their next commit.
    pub(in crate::state) fn rescale_image(&mut self, index: usize) {
        if crate::gpu::dmabuf::samples_current(&self.render.gpu, &self.surfaces[index]) {
            self.restore_dma_placement(index);
            return;
        }

        self.materialize_native(index, false);
        let surface = &mut self.surfaces[index];
        let scale = surface.scale;

        if surface.held.is_some() || surface.hdr.is_some() || !surface.has_committed_buffer {
            return;
        }

        if let Some(color) = surface.solid_pixel {
            surface.scaling.placement = surface.scaling.current.place((1, 1), scale).ok();
            self.import_solid(index, color);
            let surface = &mut self.surfaces[index];

            if let Some(gpu) = &mut self.render.gpu {
                gpu.damage(surface);
            }

            surface.damage.clear();
            return;
        }

        // Put the buffer-size image back as the shown one.
        surface.restore_row_crop();
        surface.scaling.gpu_pixels = None;

        if let Some(parked) = surface.scaling.other.take() {
            surface.pixels = parked.pixels;
            surface.image_w = parked.width;
            surface.image_h = parked.height;
        }

        self.show_buffer_image(index);
    }

    /// Makes the buffer-size image in `Surface::pixels` the shown one at the surface
    /// scale: placement, resample and damage as after a commit of that whole image.
    pub(in crate::state) fn show_buffer_image(&mut self, index: usize) {
        let surface = &mut self.surfaces[index];
        let scale = surface.scale;
        let buffer = (surface.image_w, surface.image_h);
        let bytes = buffer.0 as usize * buffer.1 as usize * 4;

        if buffer.0 <= 0 || buffer.1 <= 0 || surface.pixels.len() < bytes {
            return;
        }

        surface.solid_rows.clear();
        surface
            .solid_rows
            .resize(if surface.alpha { buffer.1 as usize } else { 0 }, None);
        surface.damage.clear();
        surface.damage.add(Rect::new(0, 0, buffer.0, buffer.1));

        let placement = surface.scaling.current.place(buffer, scale).ok();
        surface.scaling.placement = placement.filter(|placement| !placement.is_identity(buffer));
        surface.scaling.resample = surface.scaling.placement.is_some();
        self.finish_scaled_import(index);
        crate::profile::storage::backing(
            &self.surfaces[index],
            crate::profile::storage::Change::Scale,
        );

        let surface = &mut self.surfaces[index];

        if let Some(gpu) = &mut self.render.gpu {
            gpu.damage(surface);
        }

        surface.damage.clear();
    }
}
