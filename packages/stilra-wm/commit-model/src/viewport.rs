//! What `wp_viewporter` and `wp_fractional_scale_v1` ask of a surface: source crop,
//! destination size and preferred scale, and the images a resampled commit parks.

use crate::{downscale::Downscale, surface_image::SurfaceImage};
use wayland_protocols::wp::{
    fractional_scale::v1::server::wp_fractional_scale_v1::WpFractionalScaleV1,
    viewporter::server::wp_viewport::WpViewport,
};
use wm_core_api::{layout::Rect, pixels::PixelStorage};
use wm_output::scale::surface::{Geometry, Placement};

/// Scale-related surface state: pending and committed geometry, and the
/// protocol objects bound to the surface.
#[derive(Default)]
pub struct SurfaceScale {
    pub pending: Geometry,
    pub current: Geometry,
    pub viewport_damage: Option<Rect>,
    pub viewport: Option<WpViewport>,
    pub fractional: Option<WpFractionalScaleV1>,
    /// This commit's buffer is resampled, so importers must copy it.
    pub resample: bool,
    /// Placement of the shown image when it is resampled.
    pub placement: Option<Placement>,
    /// While resampled: the buffer-size image importers update. While
    /// importing: the physical image, swapped back in afterwards.
    /// For a full-width 1:1 crop, only the buffer dimensions are parked.
    /// Surface pixels still own all rows and expose the visible range.
    pub other: Option<Box<Swapped>>,
    /// With native Vulkan sampling, `other` holds the upload and CPU readers
    /// share a physical copy built on demand for the current commit.
    pub gpu_pixels: Option<std::cell::OnceCell<PixelStorage>>,
    /// GPU downscale of a native-scaled image into a physical-size texture.
    pub downscale: Downscale,
}

/// Image parked by the swap between buffer-size and physical pixels.
pub struct Swapped {
    pub pixels: PixelStorage,
    pub width: i32,
    pub height: i32,
}

impl SurfaceScale {
    /// Applies pending geometry on commit; returns whether it changed.
    #[inline]
    pub fn commit(&mut self) -> bool {
        let changed = self.pending != self.current;
        self.current = self.pending;

        changed
    }
}

impl Swapped {
    /// Trades the parked image with the surface's committed one.
    #[inline]
    pub fn swap_image(&mut self, image: &mut SurfaceImage) {
        std::mem::swap(&mut self.pixels, &mut image.pixels);
        std::mem::swap(&mut self.width, &mut image.w);
        std::mem::swap(&mut self.height, &mut image.h);
    }

    /// Only unchanged geometry allows incremental damage. A resize can reuse
    /// the mapping, but every target pixel must be written, even at equal area.
    pub fn target(previous: Option<Box<Self>>, width: i32, height: i32) -> (Box<Self>, bool) {
        let bytes = width as usize * height as usize * 4;
        let Some(mut image) = previous else {
            return (
                Box::new(Self {
                    pixels: PixelStorage::new(bytes),
                    width,
                    height,
                }),
                true,
            );
        };
        let full = (image.width, image.height) != (width, height) || image.pixels.len() != bytes;
        if full {
            image.pixels.resize_for_full_overwrite(bytes);
            (image.width, image.height) = (width, height);
        }
        (image, full)
    }
}
