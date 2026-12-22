//! Uploads of downscaled surfaces: buffer-size damage resampled into a
//! physical-size texture by the GPU (`state::Downscale`, `vk::Downscale`).

use super::super::{Renderer, coalesce, lazy, pinned, retention::surface_shown, scene};
use super::surface::Parts;
use crate::state::{State, Surface};
use std::io::Result;
use stilra_sys_vulkan::vk::{Downscale, DownscaleSource, Uploads};
use wm_core::layout::Rect;

impl Renderer {
    /// Lets this frame downscale the texture of one hidden window that went quiet before
    /// its commits could choose it.
    pub(super) fn downscale_quiet(&self, state: &mut State) {
        let now = stilra_sys::time::monotonic_ns();
        let shown = |surface: &Surface| surface_shown(state, surface);
        let Some((index, placement)) = state.quiet_native_texture(now, shown) else {
            return;
        };
        let surface = &mut state.surfaces[index];
        let spec = Downscale {
            buffer: (placement.crop.2 as u32, placement.crop.3 as u32),
            physical: (placement.physical.0 as u32, placement.physical.1 as u32),
            alpha: surface.alpha,
            window: None,
        };

        if self.core.canvas.downscale_source(surface.id, &spec) == DownscaleSource::Native {
            surface.scaling.downscale.active = true;
        }
    }
}

impl Parts<'_> {
    /// Upload the already filtered pixels once. Subsequent commits update
    /// the target with the same damage path as a GPU-generated downscale.
    pub(super) fn seed_snapshot(
        &mut self,
        uploads: &mut Uploads<'_>,
        surf: &Surface,
        place: crate::scale::surface::Placement,
    ) -> Result<()> {
        let (width, height) = place.physical;
        uploads.downscale_target(
            surf.id,
            (place.crop.2 as u32, place.crop.3 as u32),
            (width as u32, height as u32),
        )?;
        super::surface::write_full(uploads, surf, Rect::new(0, 0, width, height), &surf.pixels)?;
        self.damage.remove(&surf.id);
        Ok(())
    }

    /// Uploads `surf`'s damage through a downscale. Only for `Surface::downscaled`.
    pub(super) fn downscale(
        &mut self,
        uploads: &mut Uploads<'_>,
        surf: &Surface,
        alpha: bool,
    ) -> Result<()> {
        let (Some(image), Some(placement)) = (surf.native_scaled_image(), surf.scaling.placement)
        else {
            return Ok(());
        };
        let size = |(width, height): (i32, i32)| (width.max(0) as u32, height.max(0) as u32);
        let bounds = Rect::new(0, 0, image.width, image.height);
        let mut spec = Downscale {
            buffer: size((image.width, image.height)),
            physical: size(placement.physical),
            alpha,
            window: None,
        };
        let source = uploads.downscale_source(surf.id, &spec);

        if surf.lazy {
            if source == DownscaleSource::Missing {
                // Nothing holds the image to resample: upload as native once more.
                lazy::texture(uploads, surf.id, spec.buffer, alpha, true)?;
                return lazy::upload_commits(uploads, self.damage, self.holds, surf.id);
            }
            spec.window = self.holds.bounds(surf.id).map(scene::area);
            let (damage, holds, id) = (&mut *self.damage, &mut *self.holds, surf.id);
            uploads.gpu_upload_boundary(0);
            uploads.downscale(id, spec, |uploads| {
                lazy::upload_commits(uploads, damage, holds, id)
            })?;
            uploads.gpu_upload_boundary(id);
            return Ok(());
        }

        let full = source == DownscaleSource::Missing;
        self.merged.clear();
        if full {
            self.merged.push(bounds);
        } else if let Some((_, damage)) = self.damage.get(&surf.id) {
            coalesce::coalesce(
                damage.iter().map(|rect| rect.clip(bounds)),
                coalesce::UPLOAD,
                self.merged,
            );
        }
        if let Some((_, damage)) = self.damage.get_mut(&surf.id) {
            damage.clear();
        }
        if self.merged.is_empty() {
            return Ok(());
        }

        spec.window = self
            .merged
            .iter()
            .copied()
            .reduce(Rect::union)
            .map(scene::area);
        let rects = &*self.merged;
        uploads.gpu_upload_boundary(0);
        uploads.downscale(surf.id, spec, |uploads| {
            pinned::write_all(uploads, surf, rects, &image.pixels, image.width)
        })?;
        uploads.gpu_upload_boundary(surf.id);
        Ok(())
    }
}

#[cfg(feature = "unit-tests")]
#[path = "downscale_tests.rs"]
mod tests;
