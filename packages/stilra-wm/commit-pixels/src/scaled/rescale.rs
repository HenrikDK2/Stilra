use super::{Rect, State};
use crate::scaled::{
    ScaledStateOps as _, crop::ScaledCropSurfaceOps as _, gpu::ScaledGpuStateOps as _,
    texture::ScaledTextureStateOps as _,
};
use crate::shm_restore::ShmRestoreStateOps as _;
use wm_commit_dmabuf::renderer_damage::GpuDamageRenderer;
use wm_commit_intake::snapshot::ScaledSnapshotSurfaceOps as _;

/// `State` operations of this module.
pub trait ScaledRescaleStateOps {
    /// After a surface scale change: rebuilds the shown image of surface
    /// `index` from its buffer-size pixels at the new physical size.
    /// Surfaces without CPU pixels catch up on their next commit.
    fn rescale_image(&mut self, index: usize);

    /// Makes the buffer-size image in `Surface::pixels` the shown one at the surface
    /// scale: placement, resample and damage as after a commit of that whole image.
    fn show_buffer_image(&mut self, index: usize);
}

impl ScaledRescaleStateOps for State {
    fn rescale_image(&mut self, index: usize) {
        if wm_commit_intake::sampled::samples_current(&self.render.gpu, &self.surfaces[index]) {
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

        if surface.held.is_some() || surface.image.hdr.is_some() || !surface.image.committed {
            return;
        }

        if let Some(color) = surface.image.solid_pixel {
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
            surface.image.pixels = parked.pixels;
            surface.image.w = parked.width;
            surface.image.h = parked.height;
        }

        self.show_source(index);
    }

    #[inline]
    fn show_buffer_image(&mut self, index: usize) {
        self.surfaces[index].scaling.downscale.snapshot_buffer = None;
        self.show_source(index);
    }
}

trait ScaledRescaleStateLocal {
    fn show_source(&mut self, index: usize);
}

impl ScaledRescaleStateLocal for State {
    fn show_source(&mut self, index: usize) {
        let surface = &mut self.surfaces[index];
        let buffer = (surface.image.w, surface.image.h);
        if buffer.0 <= 0 || buffer.1 <= 0 {
            return;
        }

        let bytes = (buffer.0 as usize)
            .checked_mul(buffer.1 as usize)
            .and_then(|area| area.checked_mul(4));
        if bytes.is_none_or(|len| surface.image.pixels.len() < len) {
            return;
        }

        surface.image.solid_rows.clear();
        surface.image.solid_rows.resize(
            if surface.image.alpha {
                buffer.1 as usize
            } else {
                0
            },
            None,
        );
        surface.damage.clear();
        surface.damage.add(Rect::new(0, 0, buffer.0, buffer.1));

        let placement = surface.place_source(buffer).ok();
        surface.scaling.placement = placement.filter(|placement| !placement.is_identity(buffer));
        surface.scaling.resample = surface.scaling.placement.is_some();
        self.finish_scaled_import(index);
        wm_ops_base::profile::storage::backing(
            &self.surfaces[index],
            wm_ops_base::profile::storage::Change::Scale,
        );

        let surface = &mut self.surfaces[index];

        if let Some(gpu) = &mut self.render.gpu {
            gpu.damage(surface);
        }

        surface.damage.clear();
    }
}
