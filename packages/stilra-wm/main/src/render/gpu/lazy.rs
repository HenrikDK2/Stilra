//! Commit-time copies into upload staging for surfaces that keep no CPU pixels.
use crate::{
    commit::lazy_leave::LazyLeaveStateOps as _,
    state::{State, Surface},
};
use std::io::Result;
use stilra_sys_vulkan::vk::Uploads;
use wm_commit_dmabuf::sampled_surface::SampledSurfaceOps;
use wm_state::GpuRenderer as Renderer;

/// Gpu lazy behaviour of the renderer.
pub(super) trait GpuLazyPeerRenderer {
    /// The replacement renderer uploads every surface's pixels, including blurred ones.
    fn materialize_all(&mut self, state: &mut State);
}

impl GpuLazyPeerRenderer for Renderer {
    fn materialize_all(&mut self, state: &mut State) {
        for index in 0..state.surfaces.len() {
            state.materialize_from(index, self, crate::profile::storage::Read::Renderer);
        }
    }
}

/// Records the copies of commits that went to staging; the texture needs no pixels.
pub(super) fn upload_commits(
    uploads: &mut Uploads<'_>,
    damage: &mut std::collections::HashMap<u32, ((i32, i32), crate::render::Damage)>,
    holds: &mut wm_gpu_model::holds::Holds,
    id: u32,
) -> Result<()> {
    let stats = uploads.commit_stats_take(id);

    if holds.holds(id) {
        let mut upload = crate::profile::surfaces::upload(id, false);
        uploads.gpu_upload_boundary(0);
        // Staged commits are older than the held buffer.
        if uploads.apply_commits(id)? {
            uploads.order_upload_writes();
        }
        holds.record(uploads, id)?;
        crate::profile::surfaces::upload_routes(
            &mut upload,
            id,
            &[stats, uploads.write_stats_take(id)],
        );
        uploads.gpu_upload_boundary(id);
        damage.remove(&id);

        return Ok(());
    }

    // No commit since the last frame: nothing to upload and no upload to report.
    if stats.rects == 0 {
        uploads.apply_commits(id)?;
        damage.remove(&id);

        return Ok(());
    }

    let mut upload = crate::profile::surfaces::upload(id, false);
    crate::profile::surfaces::upload_routes(&mut upload, id, &[stats]);
    uploads.gpu_upload_boundary(0);
    uploads.apply_commits(id)?;
    uploads.gpu_upload_boundary(id);
    damage.remove(&id);

    Ok(())
}

/// Whether a `width`x`height` image is beyond the largest texture. Such a surface
/// is neither uploaded nor drawn: failing its texture would read as a lost device
/// and force software rendering for the session (WM-16).
pub(super) fn oversized(width: i32, height: i32) -> bool {
    let limit = stilra_sys_vulkan::vk::MAX_TEXTURE_EDGE as i32;

    width > limit || height > limit
}

/// Whether `surface` has no texture: its image is empty or oversized. Imported
/// dma-bufs bring their own image.
pub(super) fn without_texture(surface: &Surface) -> bool {
    let (width, height) = surface
        .native_scaled_image()
        .map_or((surface.image.w, surface.image.h), |image| {
            (image.width, image.height)
        });

    let skipped = surface.dma.current.is_none() && oversized(width, height);

    if skipped && surface.trace.oversized.get() != (width, height) {
        surface.trace.oversized.set((width, height));
        crate::profile::surfaces::oversized(surface.id, width, height);
    } else if !skipped {
        surface.trace.oversized.set((0, 0));
    }

    (surface.image.w <= 0 || surface.image.h <= 0) || skipped
}

/// Whether the renderer draws `surface` only from its native image: a converted
/// dma-buf on a native output path (`Direct`, `Copy`, or `Over`) with `shadow == false`
/// needs no SDR shadow texture.
pub(super) fn shadowless(surface: &Surface) -> bool {
    (surface.rect.is_some() || surface.visual.is_some())
        && surface.image.hdr.as_deref().is_some_and(|image| {
            image.is_gpu() && !image.shadow.get() && image.output_path().is_some()
        })
}

/// Makes texture `id`; true when its pixels must all be uploaded.
pub(super) fn texture(
    uploads: &mut Uploads<'_>,
    id: u32,
    (width, height): (u32, u32),
    alpha: bool,
    linear: bool,
) -> Result<bool> {
    if linear {
        uploads.linear_texture(id, width, height, alpha)
    } else {
        uploads.texture(id, width, height, alpha)
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::oversized;

    #[stilra_unit::test]
    fn only_images_past_the_texture_limit_are_skipped() {
        let limit = stilra_sys_vulkan::vk::MAX_TEXTURE_EDGE as i32;

        assert!(!oversized(limit, limit));
        assert!(oversized(limit + 1, 1));
        assert!(oversized(1, limit + 1));
    }
}
