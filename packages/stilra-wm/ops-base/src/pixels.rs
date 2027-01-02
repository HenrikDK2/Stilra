//! A surface's pixels at the size the monitor shows.

use crate::profile::pixels::scaling;
use wm_core_api::pixels::PixelStorage;
use wm_output::scale::resample::{Source, resample};
use wm_state::Surface;

pub trait PhysicalPixels {
    /// The shown pixels; a native-scaled CPU copy is made on first read.
    fn physical_pixels(&self) -> &PixelStorage;
}

impl PhysicalPixels for Surface {
    #[inline]
    fn physical_pixels(&self) -> &PixelStorage {
        // A textured-only surface has no pixels until `State::materialize_pixels`.
        if let Some(cache) = &self.scaling.gpu_pixels
            && let Some(native) = &self.scaling.other
            && self.image.pixels.is_empty()
            && !self.image.upload.lazy
        {
            return cache.get_or_init(|| {
                let source = Source {
                    pixels: &native.pixels,
                    width: native.width,
                    height: native.height,
                    ten_bit: false,
                };

                let placement = self
                    .scaling
                    .placement
                    .as_ref()
                    .expect("textured-only pixels have a placement");
                let _scale = scaling(self, *placement, 4, (native.width, native.height));
                let (width, height) = placement.physical;
                let mut pixels = PixelStorage::new(width as usize * height as usize * 4);
                resample(&source, placement, &mut pixels, (0, 0, width, height));
                pixels
            });
        }

        &self.image.pixels
    }
}
