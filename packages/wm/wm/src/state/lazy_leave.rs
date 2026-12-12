//! Leaving the textured-only state: reading the pixels back, or forgetting the texture.

use super::{PixelStorage, State};
use crate::handlers::Buffer;

impl State {
    /// Rebuilds `Surface::pixels` from the texture and the commits not yet uploaded.
    pub(crate) fn materialize_pixels(&mut self, index: usize) {
        if let Some(mut gpu) = self.render.gpu.take() {
            self.materialize_from(index, &mut gpu);
            self.render.gpu = Some(gpu);
        }
    }

    /// `materialize_pixels` while the renderer is out of `State` during composition.
    pub(crate) fn materialize_from(&mut self, index: usize, gpu: &mut crate::gpu::Renderer) {
        if !self.surfaces[index].lazy {
            return;
        }

        let surface = &self.surfaces[index];
        let id = surface.id;
        // A native-scaled texture holds the buffer-size image.
        let (width, height) = surface
            .native_scaled_image()
            .map_or((surface.image_w, surface.image_h), |image| {
                (image.width, image.height)
            });
        let bytes = width.max(0) as usize * height.max(0) as usize * 4;
        let mut pixels = PixelStorage::new(bytes);

        if let Err(error) = gpu.read_pixels(id, &mut pixels) {
            stilra_log::warn!("renderer", "cannot read back surface pixels: {error}");
        }

        // The pixels now hold those commits; the frame uploads them by damage.
        gpu.release_commits(id);

        let surface = &mut self.surfaces[index];
        surface.lazy = false;
        surface.forget_row_hashes();
        surface.solid_rows.iter_mut().for_each(|row| *row = None);
        surface.restore_pixels(pixels);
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

        if let Some(gpu) = &mut self.render.gpu {
            gpu.release_commits(id);
        }

        let surface = &mut self.surfaces[index];
        surface.lazy = false;
        surface.forget_row_hashes();
        surface.forget_native_texture();
    }

    /// A commit that is not an shm buffer reads the pixels first, or just forgets
    /// the texture when the surface unmaps.
    pub(super) fn leave_lazy_for_other_buffer(&mut self, index: usize, shm: bool) {
        let s = &mut self.surfaces[index];

        if shm || s.pending.is_preserved() {
            return;
        }

        s.shm_source = None;

        if s.lazy {
            // A closing window keeps its last pixels for the close animation.
            if s.pending.as_set().is_some() || s.mapped {
                self.materialize_pixels(index);
            } else {
                self.drop_lazy(index);
            }
        }
    }
}
