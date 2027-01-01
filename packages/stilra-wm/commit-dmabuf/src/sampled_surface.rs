//! The images of a surface the renderer samples or scales.
use wm_commit_model::viewport::Swapped;
use wm_core_api::pixels::PixelStorage;
use wm_state::Surface;

/// The images of a surface, as sampling sees them.
pub trait SampledSurfaceOps {
    fn resize_sampled(&mut self, _: (i32, i32));

    fn native_scaled_image(&self) -> Option<&Swapped>;
}

impl SampledSurfaceOps for Surface {
    #[inline]
    fn resize_sampled(&mut self, (width, height): (i32, i32)) {
        (self.image.w, self.image.h) = (width, height);

        if !self.image.pixels.is_empty() {
            self.image.pixels = PixelStorage::default();
        }

        self.image.solid_rows.clear();
    }

    #[inline]
    fn native_scaled_image(&self) -> Option<&Swapped> {
        self.scaling.gpu_pixels.as_ref()?;
        self.scaling.other.as_deref()
    }
}
