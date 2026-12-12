//! Commit-time placement of buffers that do not match physical size.

mod gpu;
mod texture;

use super::{PixelStorage, Rect, State};
use crate::handlers::{single_pixel_buffer::SolidPixel, viewporter::Swapped};
use crate::scale::resample::{Source, resample};
use crate::scale::surface::Invalid;
use wayland_protocols::wp::viewporter::server::wp_viewport;
use wayland_server::Resource;
use wayland_server::protocol::wl_surface;

/// Largest buffer side imported for resampling.
pub(crate) const MAX_SIDE: i32 = 8192;

impl State {
    /// Size of the pending buffer, if the commit attaches one.
    fn pending_buffer_size(&self, index: usize) -> Option<(i32, i32)> {
        let buffer = self.surfaces[index].pending.as_set()?;

        if let Some(shm) = buffer.data::<crate::handlers::Buffer>() {
            return Some((shm.w, shm.h));
        }

        if buffer.data::<SolidPixel>().is_some() {
            return Some((1, 1));
        }

        let image = buffer.data::<crate::handlers::linux_dmabuf::Image>()?;

        Some((image.width, image.height))
    }

    /// Before importing: places the pending buffer, posts protocol errors,
    /// and puts the buffer-size image back where importers expect it.
    /// Returns false when the commit raised a protocol error.
    pub(super) fn begin_scaled_import(&mut self, index: usize) -> bool {
        self.materialize_native(index, true);
        let mut buffer = self.pending_buffer_size(index);
        let surface = &mut self.surfaces[index];
        let scale = surface.scale;
        let changed = surface.scaling.commit();

        if surface.pending.is_preserved()
            && crate::gpu::dmabuf::samples_current(&self.render.gpu, surface)
        {
            if changed {
                return self.restore_dma_placement(index);
            }

            surface.scaling.resample = surface.scaling.placement.is_some();
            return true;
        }

        let existing_solid = surface
            .solid_pixel
            .filter(|_| changed && surface.pending.is_preserved());
        // A crop-only commit can reuse the retained buffer-size pixels.
        let retained = surface
            .scaling
            .other
            .as_deref()
            .filter(|_| changed && surface.pending.is_preserved())
            .map(|source| (source.width, source.height));

        if existing_solid.is_some() {
            buffer = Some((1, 1));
        } else if retained.is_some() {
            buffer = retained;
        }

        // Role-less surfaces (cursors) import nothing, so there is nothing to resample.
        if !surface.has_role() {
            surface.scaling.resample = false;
            return true;
        }

        let Some(buffer) = buffer else {
            surface.scaling.resample = false;
            return true;
        };

        let placement = match surface.scaling.current.place(buffer, scale) {
            Ok(placement) => placement,
            Err(problem) => {
                post_placement_error(&surface.obj, surface.scaling.viewport.as_ref(), problem);
                return false;
            }
        };

        let resample = !placement.is_identity(buffer);
        surface.scaling.resample = resample;
        let next = resample.then_some(placement);
        let placement_changed = surface.scaling.placement != next;

        if placement_changed && let Some(rect) = surface.rect {
            self.dirty.add(rect);
        }

        // Importers update the buffer-size image; park the physical one.
        let native = surface.scaling.gpu_pixels.take().is_some();

        if let Some(parked) = surface.scaling.other.take() {
            let physical = Swapped {
                pixels: std::mem::replace(&mut surface.pixels, parked.pixels),
                width: surface.image_w,
                height: surface.image_h,
            };

            surface.image_w = parked.width;
            surface.image_h = parked.height;
            surface.solid_rows.clear();
            surface.solid_rows.resize(
                if surface.alpha {
                    parked.height as usize
                } else {
                    0
                },
                None,
            );

            if resample && !native && !placement_changed {
                surface.scaling.other = Some(Box::new(physical));
            }
        }

        surface.scaling.placement = next;

        if placement_changed && let Some((width, height)) = retained {
            surface.damage.add(Rect::new(0, 0, width, height));
        }

        if let Some(color) = existing_solid {
            self.import_solid(index, color);
        }

        true
    }

    /// Keep a uniform image as a color and its physical extent.
    pub(super) fn import_solid(&mut self, index: usize, color: [u8; 4]) {
        let surface = &mut self.surfaces[index];
        let (width, height) = surface.scaling.placement.map_or((1, 1), |p| p.physical);
        surface.pixels = PixelStorage::default();
        surface.solid_rows.clear();
        surface.solid_rows.resize(height as usize, Some(color));
        surface.image_w = width;
        surface.image_h = height;
        surface.alpha = true;
        surface.ten_bit = false;
        surface.held = None;
        surface.hdr = None;
        surface.scaling.resample = false;
        surface.scaling.other = None;
        surface.scaling.gpu_pixels = None;
        surface.damage.add(Rect::new(0, 0, width, height));
        surface.solid_pixel = Some(color);
    }

    /// Largest image importers keep for surface `index`: the output, or the
    /// buffer itself when it is resampled afterwards.
    pub(crate) fn import_limit(&self, index: usize) -> (i32, i32) {
        if self.surfaces[index].scaling.resample {
            (MAX_SIDE, MAX_SIDE)
        } else {
            (self.w, self.h)
        }
    }

    /// After importing: resamples the damaged area into the physical image
    /// and turns the commit's damage into physical pixels.
    pub(crate) fn finish_scaled_import(&mut self, index: usize) {
        let surface = &mut self.surfaces[index];

        if !surface.scaling.resample {
            return;
        }

        surface.scaling.resample = false;

        let Some(placement) = surface.scaling.placement else {
            return;
        };

        if crate::gpu::dmabuf::samples_current(&self.render.gpu, surface) {
            let _scale = crate::profile::pixels::scaling(
                surface,
                placement,
                3,
                (surface.image_w, surface.image_h),
            );
            surface.project_sampled_damage(placement);
            return;
        }

        if let Some(gpu) = &mut self.render.gpu
            && surface.can_sample_native(placement)
        {
            let _scale = crate::profile::pixels::scaling(
                surface,
                placement,
                2,
                (surface.image_w, surface.image_h),
            );
            surface.defer_resample(gpu, placement);
            return;
        }

        let _scale = crate::profile::pixels::scaling(
            surface,
            placement,
            1,
            (surface.image_w, surface.image_h),
        );
        let (width, height) = placement.physical;
        let bytes = width as usize * height as usize * 4;
        let mut physical = surface
            .scaling
            .other
            .take()
            .filter(|parked| {
                (parked.width, parked.height) == (width, height) && parked.pixels.len() >= bytes
            })
            .map(|parked| parked.pixels);
        let full = physical.is_none();
        let mut target = physical.take().unwrap_or_else(|| PixelStorage::new(bytes));

        let areas = if full {
            vec![Rect::new(0, 0, width, height)]
        } else {
            surface
                .damage
                .iter()
                .map(|rect| placement.physical_damage(rect))
                .collect()
        };

        fill_solid_rows(surface);

        let source = Source {
            pixels: &surface.pixels,
            width: surface.image_w,
            height: surface.image_h,
            ten_bit: surface.ten_bit,
        };

        let _resample = crate::profile::surfaces::resample(surface.id);

        for &Rect { x, y, w, h } in &areas {
            let _scale = stilra_trace::profile::span!("scale");
            resample(&source, &placement, &mut target, (x, y, w, h));
        }

        let unscaled = Swapped {
            pixels: std::mem::replace(&mut surface.pixels, target),
            width: surface.image_w,
            height: surface.image_h,
        };

        surface.scaling.other = Some(Box::new(unscaled));
        surface.image_w = width;
        surface.image_h = height;
        surface.solid_rows.clear();
        surface
            .solid_rows
            .resize(if surface.alpha { height as usize } else { 0 }, None);

        surface.damage.clear();

        for area in areas {
            surface.damage.add(area);
        }
    }
}

impl State {
    /// After a surface scale change: rebuilds the shown image of surface
    /// `index` from its buffer-size pixels at the new physical size.
    /// Surfaces without CPU pixels catch up on their next commit.
    pub(super) fn rescale_image(&mut self, index: usize) {
        if crate::gpu::dmabuf::samples_current(&self.render.gpu, &self.surfaces[index]) {
            self.restore_dma_placement(index);
            return;
        }

        self.materialize_native(index, false);
        let surface = &mut self.surfaces[index];
        let scale = surface.scale;

        if surface.held.is_some() || surface.hdr.is_some() || !surface.has_committed_buffer {
            return;
        }

        if let Some(color) = surface.solid_pixel {
            surface.scaling.placement = surface.scaling.current.place((1, 1), scale).ok();
            self.import_solid(index, color);
            let surface = &mut self.surfaces[index];

            if let Some(gpu) = &mut self.render.gpu {
                gpu.damage(surface);
            }

            surface.damage.clear();
            return;
        }

        // Put the buffer-size image back as the shown one.
        surface.scaling.gpu_pixels = None;

        if let Some(parked) = surface.scaling.other.take() {
            surface.pixels = parked.pixels;
            surface.image_w = parked.width;
            surface.image_h = parked.height;
        }

        self.show_buffer_image(index);
    }

    /// Makes the buffer-size image in `Surface::pixels` the shown one at the surface
    /// scale: placement, resample and damage as after a commit of that whole image.
    pub(super) fn show_buffer_image(&mut self, index: usize) {
        let surface = &mut self.surfaces[index];
        let scale = surface.scale;
        let buffer = (surface.image_w, surface.image_h);
        let bytes = buffer.0 as usize * buffer.1 as usize * 4;

        if buffer.0 <= 0 || buffer.1 <= 0 || surface.pixels.len() < bytes {
            return;
        }

        surface.solid_rows.clear();
        surface
            .solid_rows
            .resize(if surface.alpha { buffer.1 as usize } else { 0 }, None);
        surface.damage.clear();
        surface.damage.add(Rect::new(0, 0, buffer.0, buffer.1));

        let placement = surface.scaling.current.place(buffer, scale).ok();
        surface.scaling.placement = placement.filter(|placement| !placement.is_identity(buffer));
        surface.scaling.resample = surface.scaling.placement.is_some();
        self.finish_scaled_import(index);
        crate::profile::storage::backing(
            &self.surfaces[index],
            crate::profile::storage::Change::Scale,
        );

        let surface = &mut self.surfaces[index];

        if let Some(gpu) = &mut self.render.gpu {
            gpu.damage(surface);
        }

        surface.damage.clear();
    }
}

/// Uniform rows were imported as a color only; scaling samples every texel.
fn fill_solid_rows(surface: &mut super::Surface) {
    let row_bytes = surface.image_w as usize * 4;

    if row_bytes == 0 {
        return;
    }

    for (row, solid) in surface
        .pixels
        .chunks_exact_mut(row_bytes)
        .zip(&mut surface.solid_rows)
    {
        if let Some(color) = solid.take() {
            row.as_chunks_mut::<4>().0.fill(color);
        }
    }
}

fn post_placement_error(
    surface: &wl_surface::WlSurface,
    viewport: Option<&wp_viewport::WpViewport>,
    problem: Invalid,
) {
    match (problem, viewport) {
        (Invalid::TooLarge, Some(viewport)) => {
            viewport.post_error(wp_viewport::Error::BadSize, "destination too large")
        }
        (Invalid::TooLarge, None) => {
            surface.post_error(wl_surface::Error::InvalidSize, "surface too large")
        }
        (Invalid::BufferSize, _) => surface.post_error(
            wl_surface::Error::InvalidSize,
            "buffer size is not a multiple of the buffer scale",
        ),
        (Invalid::SourceSize, Some(viewport)) => viewport.post_error(
            wp_viewport::Error::BadSize,
            "source size is not integer and no destination is set",
        ),
        (Invalid::OutOfBuffer, Some(viewport)) => viewport.post_error(
            wp_viewport::Error::OutOfBuffer,
            "source rectangle extends outside the buffer",
        ),
        (_, None) => surface.post_error(0u32, "invalid viewport"),
    }
}
