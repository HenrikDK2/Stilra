//! Uploads of downscaled surfaces: buffer-size damage resampled into a
//! physical-size texture by the GPU (`commit::scaled::Downscale`, `vk::Downscale`).
use wm_commit_dmabuf::sampled_surface::SampledSurfaceOps;
use wm_gpu::coalesce;

use crate::compose::surface::Parts;
use std::io::Result;
use stilra_sys_vulkan_canvas::{Downscale, DownscaleSource, Uploads};
use wm_core_api::layout::Rect;
use wm_gpu_paint::pinned;
use wm_gpu_scene::lazy;
use wm_gpu_scene::scene;
use wm_state::Surface;

impl Parts<'_> {
    /// Upload the already filtered pixels once. Subsequent commits update
    /// the target with the same damage path as a GPU-generated downscale.
    pub fn seed_snapshot(
        &mut self,
        uploads: &mut Uploads<'_>,
        surf: &Surface,
        place: wm_output::scale::surface::Placement,
    ) -> Result<()> {
        let (width, height) = place.physical;
        uploads.downscale_target(
            surf.id,
            (place.crop.2 as u32, place.crop.3 as u32),
            (width as u32, height as u32),
        )?;
        crate::compose::surface::write_full(
            uploads,
            surf,
            Rect::new(0, 0, width, height),
            &surf.image.pixels,
        )?;
        self.damage.remove(&surf.id);
        Ok(())
    }

    /// Uploads `surf`'s damage through a downscale. Only for `Surface::downscaled`.
    pub fn downscale(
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

        if surf.image.upload.lazy {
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
