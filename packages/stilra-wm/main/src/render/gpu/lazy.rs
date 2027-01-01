//! Commit-time copies into upload staging for surfaces that keep no CPU pixels.
use super::{Renderer, scene};
use crate::render::gpu::shm_holds::GpuShmHoldsNearRenderer;
use crate::render::gpu::shm_holds::GpuShmHoldsRenderer;
use crate::{
    commit::{lazy_leave::LazyLeaveStateOps as _, scaled::gpu::ScaledGpuSurfaceOps as _},
    state::{PixelStorage, State, Surface},
};
use std::io::Result;
use stilra_sys_vulkan::vk::{DetachedRows, Uploads};
use wm_core::layout::Rect;

/// Gpu lazy behaviour of the renderer.
pub(crate) trait GpuLazyRenderer {
    /// Whether a commit to `surface` can go straight to its texture: the texture
    /// shows everything committed before, or the surface is already textured-only.
    /// A native-scaled image keeps a buffer-size texture sampled with linear filtering;
    /// while a placed buffer imports, the surface's image is that buffer-size one.
    fn takes_commits(&self, surface: &Surface) -> bool;
    /// The surface keeps CPU pixels again: free the staging kept for its commits.
    fn release_commits(&mut self, id: u32);
    /// Packed BGRA rows of `rect` that the next frame uploads to texture `id`.
    fn commit_rows(&mut self, id: u32, rect: Rect) -> Result<&mut [u8]>;
    /// Rejected worker rows require a fresh inline copy of this damage.
    fn commit_prepared(&mut self, id: u32, regions: &mut Vec<(Rect, DetachedRows)>) -> bool;
    /// Takes back a detached copy that will not be uploaded.
    fn commit_return(&mut self, id: u32, rows: DetachedRows);
    /// Number of commits of texture `id` waiting for upload and the area they cover.
    fn commit_extent(&self, id: u32) -> (usize, Option<Rect>);
    /// Reads the texture as the surface returns to CPU storage. Drop an idle
    /// staging spare before allocating another image of the same size. Pending
    /// commits and held buffers still need their staging through the read.
    fn take_pixels(&mut self, id: u32, bytes: usize) -> Result<PixelStorage>;
    /// Reads texture `id` and its pending commits into fresh storage.
    /// Waits for the frame in flight: a `texture-readback` span (surface, bytes) on the
    /// main thread is a stall the profile should name.
    fn read_pixels(&mut self, id: u32, bytes: usize) -> Result<PixelStorage>;
    /// Hands the texture of closing surface `id` to its snapshot, without a readback.
    /// False when the texture does not hold the last committed image.
    fn keep_closing_texture(&mut self, id: u32, snapshot: u32) -> bool;
    fn discard_commits(&mut self, id: u32);
}

impl GpuLazyRenderer for Renderer {
    fn takes_commits(&self, surface: &Surface) -> bool {
        let (width, height, linear) = surface.native_scaled_image().map_or(
            (surface.image.w, surface.image.h, surface.scaling.resample),
            |image| (image.width, image.height, true),
        );
        let uploaded = self
            .core
            .damage
            .get(&surface.id)
            .is_none_or(|(_, damage)| damage.is_empty());

        // A downscale target takes buffer-size commits too (`compose::downscale`).
        let buffer = (width.max(0) as u32, height.max(0) as u32);
        let target = surface.scaling.downscale.active
            && surface.scaling.placement.is_some_and(|placement| {
                let (width, height) = placement.physical;
                let size = (width.max(0) as u32, height.max(0) as u32);
                self.core.canvas.downscale_buffer(surface.id, size) == Some(buffer)
            });

        (target
            || self.core.canvas.texture_matches(
                surface.id,
                buffer.0,
                buffer.1,
                surface.image.alpha,
                linear,
            ))
            && (surface.image.upload.lazy || uploaded)
    }

    fn release_commits(&mut self, id: u32) {
        self.drop_shm_hold(id);
        self.core.canvas.commit_release(id);
    }

    fn commit_rows(&mut self, id: u32, rect: Rect) -> Result<&mut [u8]> {
        self.core
            .canvas
            .commit_reserve(id, scene::area(rect))
            .inspect_err(|error| {
                stilra_log::warn!("renderer", "cannot stage SHM damage: {error}");
            })
    }

    fn commit_prepared(&mut self, id: u32, regions: &mut Vec<(Rect, DetachedRows)>) -> bool {
        let mut complete = !regions.is_empty();
        for (rect, rows) in regions.drain(..) {
            if let Err(rows) = self.core.canvas.commit_attach(id, scene::area(rect), rows) {
                self.commit_return(id, rows);
                complete = false;
            }
        }
        complete
    }

    #[inline]
    fn commit_return(&mut self, id: u32, rows: DetachedRows) {
        self.core.canvas.commit_return(id, rows);
    }

    fn commit_extent(&self, id: u32) -> (usize, Option<Rect>) {
        let (count, area) = self.core.canvas.commit_extent(id);

        (
            count,
            area.map(|a| Rect::new(a.x, a.y, a.width as i32, a.height as i32)),
        )
    }

    fn take_pixels(&mut self, id: u32, bytes: usize) -> Result<PixelStorage> {
        let pending = self.shm_holds.holds(id) || self.core.canvas.commit_pending(id);

        if !pending {
            self.release_commits(id);
        }

        let pixels = self.read_pixels(id, bytes);

        if pending && pixels.is_ok() {
            self.release_commits(id);
        }

        pixels
    }

    fn read_pixels(&mut self, id: u32, bytes: usize) -> Result<PixelStorage> {
        let span =
            stilra_trace::profile::span!("texture-readback", [id.into(), bytes as u64, 0, 0]);
        // A buffer held for a GPU copy is a pending commit too.
        self.flush_shm_hold(id)?;
        let canvas = &mut self.core.canvas;
        let result = if let Some(mut span) = span {
            let (result, timing) = canvas.timed_texture_pixels(id, bytes);
            crate::profile::storage::download(&mut span, id, result.is_ok(), timing);
            result
        } else {
            canvas.read_texture_pixels(id, bytes)
        };
        result.map(PixelStorage::from)
    }

    fn keep_closing_texture(&mut self, id: u32, snapshot: u32) -> bool {
        !self.shm_holds.holds(id)
            && !self.core.canvas.dmabuf_sampled(id)
            && self
                .core
                .canvas
                .move_texture(id, super::ghost::ghost_texture(snapshot))
    }

    #[inline]
    fn discard_commits(&mut self, id: u32) {
        self.core.canvas.commit_discard(id);
    }
}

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
    holds: &mut super::shm_holds::Holds,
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
