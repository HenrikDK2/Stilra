//! Forgetting what a surface displays.

use wm_core_api::pixels::PixelStorage;
use wm_state::Surface;

/// Lifecycle behaviour of the surface's pixels.
pub trait LifecycleSurface {
    /// After any close snapshot has taken its pixels, forget both the displayed
    /// image and its scaling sources. Viewport requests belong to the surface.
    fn discard_image(&mut self);
}

impl LifecycleSurface for Surface {
    fn discard_image(&mut self) {
        if !self.image.pixels.is_empty() {
            self.image.pixels = PixelStorage::default();
        }
        self.image.upload.lazy = false;
        self.image.solid_rows = Vec::new();
        self.scaling.other = None;
        self.scaling.gpu_pixels = None;
        self.scaling.placement = None;
        self.scaling.downscale = Default::default();
        self.scaling.resample = false;
    }
}
