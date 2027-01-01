//! Native-scaled images whose buffer-size texture is their only copy.
//!
//! While `Surface::lazy`, a native-scaled surface keeps its `Swapped` record with empty
//! pixels: the record carries the texture's buffer size, the texture holds the image,
//! and `State::materialize_pixels` reads it back into the record for CPU readers.
use crate::commit::dmabuf::sampled::surface::SampledSurfaceOps as _;
use crate::{
    commit::{lazy_leave::LazyLeaveStateOps as _, scaled::gpu::ScaledGpuSurfaceOps as _},
    state::{PixelStorage, State, Surface},
};

/// `Surface` operations of this module.
pub(crate) trait ScaledTextureSurfaceOps {
    /// Whether the shown image is, or this commit's will be, resampled on the CPU,
    /// which reads the buffer-size pixels. Native sampling reads the texture instead.
    fn cpu_resampled(&self) -> bool;

    /// Whether a native-scaled image still holds its buffer-size pixels.
    fn native_pixels_held(&self) -> bool;

    /// The texture took over the native-scaled image: drop its CPU copies.
    fn drop_native_pixels(&mut self);

    /// Puts pixels read back from the texture where the shown image keeps them.
    fn restore_pixels(&mut self, pixels: PixelStorage);

    /// The texture is gone: a native-scaled record without pixels describes nothing.
    fn forget_native_texture(&mut self);
}

impl ScaledTextureSurfaceOps for Surface {
    fn cpu_resampled(&self) -> bool {
        match self.scaling.placement {
            None => false,
            Some(placement) if self.scaling.resample => !self.can_sample_native(placement),
            Some(_) => self.native_scaled_image().is_none(),
        }
    }

    fn native_pixels_held(&self) -> bool {
        self.native_scaled_image().is_some_and(|image| {
            image.width > 0
                && image.height > 0
                && image.pixels.len() == image.width as usize * image.height as usize * 4
        })
    }

    fn drop_native_pixels(&mut self) {
        if let Some(image) = self.scaling.other.as_deref_mut()
            && self.scaling.gpu_pixels.is_some()
        {
            image.pixels = PixelStorage::default();
            self.scaling.gpu_pixels = Some(Default::default());
        }
    }

    fn restore_pixels(&mut self, pixels: PixelStorage) {
        match self.scaling.other.as_deref_mut() {
            Some(image) if self.scaling.gpu_pixels.is_some() => {
                image.pixels = pixels;
                self.scaling.gpu_pixels = Some(Default::default());
            }
            _ => self.image.pixels = pixels,
        }
    }

    fn forget_native_texture(&mut self) {
        if self
            .native_scaled_image()
            .is_some_and(|image| image.pixels.is_empty())
        {
            self.scaling.other = None;
            self.scaling.gpu_pixels = None;
        }
    }
}

/// `State` operations of this module.
pub(crate) trait ScaledTextureStateOps {
    /// A crop-only commit or a scale change may resample the image on the CPU, which
    /// reads the pixels a textured-only native-scaled surface keeps in its texture.
    fn materialize_native(&mut self, index: usize, crop_only: bool);
}

impl ScaledTextureStateOps for State {
    fn materialize_native(&mut self, index: usize, crop_only: bool) {
        let surface = &self.surfaces[index];
        let crop = surface.staged.buffer.is_preserved()
            && surface.scaling.pending != surface.scaling.current;

        if surface.image.upload.lazy
            && (surface.native_scaled_image().is_some()
                || surface.scaling.downscale.snapshot_buffer.is_some())
            && (crop || !crop_only)
        {
            self.materialize_pixels(index, crate::profile::storage::Read::Scale);
        }
    }
}
