//! What `wp_viewporter` and `wp_fractional_scale_v1` ask of a surface: source crop, destination
//! size and preferred scale. `crate::scale::surface` turns it into a placement.

use super::{PixelStorage, Rect, Resource, Surface};
use crate::scale::surface::{Geometry, Placement, WHOLE_BUFFER};
use wayland_protocols::wp::{
    fractional_scale::v1::server::wp_fractional_scale_v1::WpFractionalScaleV1,
    viewporter::server::wp_viewport::WpViewport,
};

/// Scale-related surface state: pending and committed geometry, and the
/// protocol objects bound to the surface.
#[derive(Default)]
pub struct SurfaceScale {
    pub pending: Geometry,
    pub current: Geometry,
    pub(crate) viewport_damage: Option<Rect>,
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
    pub downscale: crate::commit::scaled::Downscale,
}

/// Image parked by the swap between buffer-size and physical pixels.
pub struct Swapped {
    pub pixels: PixelStorage,
    pub width: i32,
    pub height: i32,
}

impl SurfaceScale {
    /// Applies pending geometry on commit; returns whether it changed.
    pub fn commit(&mut self) -> bool {
        let changed = self.pending != self.current;
        self.current = self.pending;

        changed
    }
}

impl Surface {
    /// Resolve viewport damage against the buffer and geometry of this commit.
    pub(crate) fn commit_viewport_damage(&mut self) {
        let geometry = self.scaling.pending;
        let damage = self.scaling.viewport_damage.take();
        self.trace.viewport_damage = None;
        let changed = geometry != self.scaling.current;

        if let Some(damage) = damage {
            let raw = damage;
            let cached = self.sub.as_ref().map(|sub| &sub.buffer);
            let buffer = self.staged.buffer.or_cached(cached).as_set();

            let size = match buffer {
                Some(buffer) => buffer
                    .data::<wm_buffer::shm::Buffer>()
                    .map(|buffer| (buffer.w, buffer.h))
                    .or_else(|| {
                        buffer
                            .data::<wm_buffer::dmabuf::Image>()
                            .map(|image| (image.width, image.height))
                    }),
                None => Some(
                    self.scaling
                        .other
                        .as_ref()
                        .map_or((self.image.w, self.image.h), |image| {
                            (image.width, image.height)
                        }),
                ),
            };

            let before = u64::from(raw.w.max(0) as u32) * u64::from(raw.h.max(0) as u32);

            if !changed
                && let Some(damage) = size.and_then(|size| geometry.viewport_damage(damage, size))
            {
                self.trace.viewport_damage = Some((before, damage));
                self.damage.add(damage);
                return;
            }

            // Why the whole buffer is uploaded instead of the mapped damage.
            let reason = if changed {
                1
            } else if size.is_none() {
                2
            } else {
                3
            };
            crate::profile::surfaces::viewport_fallback(self.id, reason, before);
        } else if !changed || self.damage.is_empty() {
            return;
        }

        self.damage.add(WHOLE_BUFFER);
    }
}
