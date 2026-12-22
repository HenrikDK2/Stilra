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

        // The smaller copy a rarely drawn window keeps would show blurred: its client has no
        // reason to draw again when its whole-number scale stays the same.
        if self.surfaces[index]
            .scaling
            .downscale
            .snapshot_buffer
            .is_some()
            && self.reimport_pixels(index)
        {
            return;
        }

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

        self.show_source(index);
    }

    /// Makes the buffer-size image in `Surface::pixels` the shown one at the surface
    /// scale: placement, resample and damage as after a commit of that whole image.
    pub(in crate::state) fn show_buffer_image(&mut self, index: usize) {
        self.surfaces[index].scaling.downscale.snapshot_buffer = None;
        self.show_source(index);
    }

    fn show_source(&mut self, index: usize) {
        let surface = &mut self.surfaces[index];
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

        let placement = surface.place_source(buffer).ok();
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

#[cfg(feature = "unit-tests")]
mod tests {
    use crate::{scale::Scale, state::PixelStorage};

    #[stilra_unit::test]
    fn hidden_downscale_keeps_logical_size_until_the_client_recommits() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let surface = &mut state.surfaces[1];
        surface.has_committed_buffer = true;
        surface.scaling.current.buffer_scale = 2;
        surface.scaling.downscale.snapshot_buffer = Some((32, 16));
        surface.image_w = 20;
        surface.image_h = 10;
        surface.pixels = PixelStorage::new(20 * 10 * 4);
        surface.pixels.fill(77);

        for (units, size) in [(180, (24, 12)), (150, (20, 10)), (120, (16, 8))] {
            state.surfaces[1].scale = Scale::from_120(units);
            state.rescale_image(1);
            let surface = &state.surfaces[1];
            assert_eq!((surface.image_w, surface.image_h), size);
            assert_eq!(surface.physical_pixels()[0], 77);
            assert_eq!(surface.scaling.current.buffer_scale, 2);
        }
    }
}
