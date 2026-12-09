//! Surfaces whose Vulkan texture is the only copy of their pixels.
//!
//! A commit into an existing texture copies the client's damage straight into upload
//! staging and the surface keeps no `Surface::pixels`. Readers that need the pixels
//! call `materialize_pixels`, which reads the texture back.
use super::{PixelStorage, Rect, State, Surface};
use crate::handlers::Buffer;
use wayland_server::Resource;

impl State {
    /// Whether this commit of `buffer` can bypass `Surface::pixels`.
    pub(super) fn lazy_commit_ok(&self, index: usize, buffer: &Buffer) -> bool {
        let surface = &self.surfaces[index];
        let Some(gpu) = &self.gpu else {
            return false;
        };

        (buffer.w, buffer.h) == (surface.image_w, surface.image_h)
            && buffer.alpha == surface.alpha
            && !buffer.ten_bit
            && self.texture_only_ok(surface, gpu)
    }

    /// Whether the surface's texture can be its only copy: no reader of its pixels is
    /// active and the texture shows everything committed so far.
    fn texture_only_ok(&self, surface: &Surface, gpu: &crate::gpu::Renderer) -> bool {
        let shown = surface.rect.is_some() || surface.visual.is_some();

        surface.mapped
            && shown
            && !surface.ten_bit
            && !surface.pixels_lost
            && !surface.captured
            && !surface.scaling.resample
            && surface.solid_pixel.is_none()
            && surface.color.is_none()
            && surface.hdr.is_none()
            && surface.held.is_none()
            && surface.dma.current.is_none()
            && surface.native_scaled_image().is_none()
            && !self.effects_enabled
            && self.banner.is_none()
            && !self.capture.blocks_direct()
            && gpu.takes_commits(surface)
    }

    /// After a frame uploaded every surface's damage, frees the CPU pixels of textured
    /// surfaces; later commits go to staging and readers read the texture back.
    pub(crate) fn release_uploaded_pixels(&mut self, gpu: &crate::gpu::Renderer) {
        for index in 0..self.surfaces.len() {
            let surface = &self.surfaces[index];
            let bytes = surface.image_w.max(0) as usize * surface.image_h.max(0) as usize * 4;

            if !surface.lazy
                && bytes > 0
                && surface.pixels.len() == bytes
                && self.texture_only_ok(surface, gpu)
            {
                let surface = &mut self.surfaces[index];
                surface.pixels = PixelStorage::default();
                surface.solid_rows.iter_mut().for_each(|row| *row = None);
                surface.lazy = true;
            }
        }
    }

    /// Copies `buffer`'s damage into staging for the next frame's texture upload.
    /// Returns false when the shm buffer is unreadable.
    pub(super) fn commit_lazily(&mut self, index: usize, buffer: &Buffer, bounds: Rect) -> bool {
        let Some(gpu) = &mut self.gpu else {
            return false;
        };

        let surface = &mut self.surfaces[index];

        if !surface.lazy {
            surface.pixels = PixelStorage::default();
            surface.lazy = true;
        }

        // Rows go to the texture as copied; no row is known solid.
        surface.solid_rows.iter_mut().for_each(|row| *row = None);
        let _copy = surface.commit_copy_span(bounds, 0);

        for damage in surface.damage.iter() {
            let damage = damage.clip(bounds);

            if damage.w == 0 || damage.h == 0 {
                continue;
            }

            let Ok(rows) = gpu.commit_rows(surface.id, damage) else {
                return false;
            };

            let row = damage.w as usize * 4;
            let source = buffer.offset + damage.y as usize * buffer.stride + damage.x as usize * 4;

            if !buffer
                .map
                .copy_rows(source, buffer.stride, rows, row, row, damage.h as usize)
            {
                return false;
            }
        }

        true
    }

    /// Rebuilds `Surface::pixels` from the texture and the commits not yet uploaded.
    pub(crate) fn materialize_pixels(&mut self, index: usize) {
        if let Some(mut gpu) = self.gpu.take() {
            self.materialize_from(index, &mut gpu);
            self.gpu = Some(gpu);
        }
    }

    /// `materialize_pixels` while the renderer is out of `State` during composition.
    pub(crate) fn materialize_from(&mut self, index: usize, gpu: &mut crate::gpu::Renderer) {
        if !self.surfaces[index].lazy {
            return;
        }

        let surface = &self.surfaces[index];
        let id = surface.id;
        let bytes = surface.image_w.max(0) as usize * surface.image_h.max(0) as usize * 4;
        let mut pixels = PixelStorage::new(bytes);

        if let Err(error) = gpu.read_pixels(id, &mut pixels) {
            stilra_log::warn!("renderer", "cannot read back surface pixels: {error}");
        }

        // The pixels now hold those commits; the frame uploads them by damage.
        gpu.discard_commits(id);

        let surface = &mut self.surfaces[index];
        surface.lazy = false;
        surface.solid_rows.iter_mut().for_each(|row| *row = None);
        surface.pixels = pixels;
    }

    /// Leaves the textured-only state before `buffer` is copied the ordinary way.
    pub(super) fn leave_lazy(&mut self, index: usize, buffer: &Buffer) {
        let surface = &self.surfaces[index];

        if !surface.lazy {
            return;
        }

        let (max_w, max_h) = self.import_limit(index);
        let same = (buffer.w.min(max_w), buffer.h.min(max_h)) == (surface.image_w, surface.image_h)
            && buffer.alpha == surface.alpha
            && buffer.ten_bit == surface.ten_bit;

        if same {
            self.materialize_pixels(index);
        } else {
            self.drop_lazy(index);
        }
    }

    /// The texture will be replaced: nothing to read back.
    pub(crate) fn drop_lazy(&mut self, index: usize) {
        let id = self.surfaces[index].id;

        if let Some(gpu) = &mut self.gpu {
            gpu.discard_commits(id);
        }

        self.surfaces[index].lazy = false;
    }

    /// A commit that is not an shm buffer reads the pixels first, or just forgets
    /// the texture when the surface unmaps.
    pub(super) fn leave_lazy_for_other_buffer(&mut self, index: usize, shm: bool) {
        let s = &self.surfaces[index];

        if s.lazy && !shm && !s.pending.is_preserved() {
            if s.pending.as_set().is_some() {
                self.materialize_pixels(index);
            } else {
                self.drop_lazy(index);
            }
        }
    }

    /// Imports `buffer` through staging when it can; otherwise leaves the textured-only
    /// state so the ordinary copy has its pixels.
    pub(super) fn import_without_pixels(
        &mut self,
        index: usize,
        buffer: &Buffer,
        plain: bool,
        retain: bool,
    ) -> Option<bool> {
        if !retain && plain && self.lazy_commit_ok(index, buffer) {
            return Some(self.import_shm_lazily(index, buffer));
        }

        self.leave_lazy(index, buffer);
        None
    }

    /// Commit of `buffer` that bypasses `Surface::pixels`; see `lazy_commit_ok`.
    pub(super) fn import_shm_lazily(&mut self, index: usize, buffer: &Buffer) -> bool {
        let bounds = Rect::new(0, 0, buffer.w, buffer.h);
        self.surfaces[index].set_shm_image(bounds, buffer);

        if self.commit_lazily(index, buffer, bounds) {
            return true;
        }

        self.surfaces[index]
            .obj
            .post_error(0u32, "unreadable shm buffer");

        false
    }

    /// The renderer lost its textures: lazy surfaces repaint from their next commit.
    pub(crate) fn forget_lazy_pixels(&mut self) {
        for surface in &mut self.surfaces {
            if surface.lazy {
                let bytes = surface.image_w.max(0) as usize * surface.image_h.max(0) as usize * 4;
                surface.lazy = false;
                surface.pixels_lost = true;
                surface.pixels = PixelStorage::new(bytes);
            }
        }
    }
}
