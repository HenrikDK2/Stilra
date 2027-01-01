//! The renderer's copies of commits that go straight to a surface's texture.
use std::io::Result;
use stilra_sys_vulkan_canvas::DetachedRows;
use wm_commit_dmabuf::sampled_surface::SampledSurfaceOps;
use wm_commit_shm::holds::{GpuShmHoldsNearRenderer as _, GpuShmHoldsRenderer as _};
use wm_core_api::layout::Rect;
use wm_core_api::pixels::PixelStorage;
use wm_gpu::area;
use wm_state::GpuRenderer as Renderer;
use wm_state::Surface;

/// High bit of a closing snapshot texture id; surface ids count up from 1.
const GHOST_TEXTURE: u32 = 1 << 31;

/// Texture id of a closing snapshot, apart from every surface id.
pub fn ghost_texture(id: u32) -> u32 {
    id | GHOST_TEXTURE
}

/// Gpu lazy behaviour of the renderer.
pub trait GpuLazyRenderer {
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
            .commit_reserve(id, area(rect))
            .inspect_err(|error| {
                stilra_log::warn!("renderer", "cannot stage SHM damage: {error}");
            })
    }

    fn commit_prepared(&mut self, id: u32, regions: &mut Vec<(Rect, DetachedRows)>) -> bool {
        let mut complete = !regions.is_empty();
        for (rect, rows) in regions.drain(..) {
            if let Err(rows) = self.core.canvas.commit_attach(id, area(rect), rows) {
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
            wm_ops_base::profile::storage::download(&mut span, id, result.is_ok(), timing);
            result
        } else {
            canvas.read_texture_pixels(id, bytes)
        };
        result.map(PixelStorage::from)
    }

    fn keep_closing_texture(&mut self, id: u32, snapshot: u32) -> bool {
        !self.shm_holds.holds(id)
            && !self.core.canvas.dmabuf_sampled(id)
            && self.core.canvas.move_texture(id, ghost_texture(snapshot))
    }

    #[inline]
    fn discard_commits(&mut self, id: u32) {
        self.core.canvas.commit_discard(id);
    }
}
