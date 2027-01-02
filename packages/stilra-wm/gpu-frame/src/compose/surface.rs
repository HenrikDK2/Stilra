//! Uploads one surface's pixels for the frame: texture, commits or damaged rects.
use wm_commit_dmabuf::sampled_surface::SampledSurfaceOps;
use wm_gpu::coalesce;

use crate::dmabuf;
use crate::dmabuf::sample::ImportsSample as _;
use lazy::upload_commits;
use std::{collections::HashMap, io::Result};
use stilra_sys_vulkan_canvas::Uploads;
use wm_commit_pixels::scaled::downscale::ScaledDownscaleSurfaceOps as _;
use wm_core_api::layout::Rect;
use wm_gpu_paint::pinned;
use wm_gpu_scene::hdr;
use wm_gpu_scene::hdr::NativeUpload as _;
use wm_gpu_scene::lazy;
use wm_ops_base::profile::surfaces;
use wm_render::hdr_shown::HdrShownState;
use wm_state::State;
use wm_state::Surface;

/// The renderer's per-surface upload state, borrowed beside the open `Uploads`.
pub struct Parts<'a> {
    pub damage: &'a mut HashMap<u32, ((i32, i32), wm_core_api::damage::Damage)>,
    pub merged: &'a mut Vec<Rect>,
    pub holds: &'a mut wm_gpu_model::holds::Holds,
    pub native: &'a mut hdr::NativeImages,
    pub imports: &'a mut dmabuf::Imports,
}

impl Parts<'_> {
    pub fn upload(
        &mut self,
        uploads: &mut Uploads<'_>,
        state: &State,
        surf: &Surface,
    ) -> Result<()> {
        // Hidden workspaces defer uploads; windows sliding out of one still draw.
        let shown = surf.rect.is_some()
            || surf.visual.is_some()
            || (state.render.anim.overview.visible() && surf.mapped);

        if !shown || state.overlay_shows(surf.id) || lazy::without_texture(surf) {
            // A textured-only surface has no pixels to defer with: its commits go to
            // the texture now, so staging does not hold them while it is hidden.
            if surf.image.upload.lazy
                && surf.mapped
                && surf.downscaled()
                && !lazy::without_texture(surf)
            {
                let alpha = texture_alpha(surf, state.render.effects_enabled);
                return self.downscale(uploads, surf, alpha);
            }
            if surf.image.upload.lazy && surf.mapped && !lazy::without_texture(surf) {
                upload_commits(uploads, self.damage, self.holds, surf.id)?;
            }

            return Ok(());
        }

        if surf.image.solid_pixel.is_some() {
            return Ok(());
        }

        let alpha = texture_alpha(surf, state.render.effects_enabled);
        let damage = self.damage.get(&surf.id).map(|(_, damage)| damage);
        let repaint = self
            .native
            .upload_for(state, uploads, surf, damage, self.merged)?;

        // Client dma-bufs are sampled in place; nothing to upload.
        let damaged = damage.is_some_and(|damage| !damage.is_empty());
        let bind = dmabuf::Bind {
            alpha,
            refresh: damaged || repaint,
            white: wm_scene::pixels::shadow_white(state, surf),
        };
        if self.imports.bind(uploads, surf, bind)? {
            self.damage.remove(&surf.id);
            return Ok(());
        }

        if surf.downscaled() {
            return self.downscale(uploads, surf, alpha);
        }

        let native = surf.native_scaled_image();
        let (width, height) = native.map_or((surf.image.w, surf.image.h), |image| {
            (image.width, image.height)
        });
        let bounds = Rect::new(0, 0, width, height);

        let size = (width as u32, height as u32);
        let fresh = lazy::texture(uploads, surf.id, size, alpha, native.is_some())?;
        let pixels = native.map_or(&surf.image.pixels, |image| &image.pixels);

        if surf.image.upload.lazy {
            upload_commits(uploads, self.damage, self.holds, surf.id)?;
            return Ok(());
        }

        if fresh || repaint {
            write_full(uploads, surf, bounds, pixels)?;
        } else if let Some((_, damage)) = self.damage.get(&surf.id) {
            coalesce::coalesce(
                damage.iter().map(|r| r.clip(bounds)),
                coalesce::UPLOAD,
                self.merged,
            );

            if !self.merged.is_empty() {
                let mut upload = surfaces::upload_rects(surf.id, self.merged, bounds);
                uploads.gpu_upload_boundary(0);

                pinned::write_all(uploads, surf, self.merged, pixels, width)?;
                surfaces::upload_routes(&mut upload, surf.id, &[uploads.write_stats_take(surf.id)]);
                uploads.gpu_upload_boundary(surf.id);
            }
        }

        if let Some((_, damage)) = self.damage.get_mut(&surf.id) {
            damage.clear();
        }
        Ok(())
    }
}

/// Attribute the first upload to its surface, including prefiltered targets.
pub fn write_full(
    uploads: &mut Uploads<'_>,
    surf: &Surface,
    bounds: Rect,
    pixels: &wm_core_api::pixels::PixelStorage,
) -> Result<()> {
    let mut upload = surfaces::upload_rects(surf.id, &[bounds], bounds);
    uploads.gpu_upload_boundary(0);
    pinned::write(uploads, surf, bounds, pixels, bounds.w)?;
    surfaces::upload_routes(&mut upload, surf.id, &[uploads.write_stats_take(surf.id)]);
    uploads.gpu_upload_boundary(surf.id);
    Ok(())
}

// Changing the view's alpha mode replaces the texture. A lazy surface
// has no other copy. Keep its original alpha and let scene::draw's opaque
// black matte supply fullscreen coverage.
pub fn texture_alpha(surface: &Surface, effects: bool) -> bool {
    let matte = effects && surface.material.force_opaque;
    surface.image.alpha && (surface.image.upload.lazy || !matte)
}
