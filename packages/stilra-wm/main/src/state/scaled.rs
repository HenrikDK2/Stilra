//! Commit-time placement of buffers that do not match physical size.

mod crop;
mod downscale;
pub(crate) use downscale::Downscale;
mod error;
use error::post_placement_error;
mod gpu;
mod rescale;
mod sampling;
mod snapshot;
mod texture;

use super::{PixelStorage, Rect, State};
use crate::handlers::{single_pixel_buffer::SolidPixel, viewporter::Swapped};
use crate::scale::resample::{Source, resample};
use wayland_server::Resource;

/// Largest buffer side imported for resampling.
pub(crate) const MAX_SIDE: i32 = 8192;

impl Swapped {
    fn swap_image(&mut self, surface: &mut super::Surface) {
        std::mem::swap(&mut self.pixels, &mut surface.image.pixels);
        std::mem::swap(&mut self.width, &mut surface.image.w);
        std::mem::swap(&mut self.height, &mut surface.image.h);
    }

    /// Only unchanged geometry allows incremental damage. A resize can reuse
    /// the mapping, but every target pixel must be written, even at equal area.
    fn target(previous: Option<Box<Self>>, width: i32, height: i32) -> (Box<Self>, bool) {
        let bytes = width as usize * height as usize * 4;
        let Some(mut image) = previous else {
            return (
                Box::new(Self {
                    pixels: PixelStorage::new(bytes),
                    width,
                    height,
                }),
                true,
            );
        };
        let full = (image.width, image.height) != (width, height) || image.pixels.len() != bytes;
        if full {
            image.pixels.resize_for_full_overwrite(bytes);
            (image.width, image.height) = (width, height);
        }
        (image, full)
    }
}

impl State {
    /// Size of the pending buffer, if the commit attaches one.
    fn pending_buffer_size(&self, index: usize) -> Option<(i32, i32)> {
        let buffer = self.surfaces[index].staged.buffer.as_set()?;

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
        let changed = surface.scaling.commit();

        if surface.staged.buffer.is_preserved()
            && crate::gpu::dmabuf::samples_current(&self.render.gpu, surface)
        {
            if changed {
                return self.restore_dma_placement(index);
            }

            surface.scaling.resample = surface.scaling.placement.is_some();
            return true;
        }

        let existing_solid = surface
            .image
            .solid_pixel
            .filter(|_| changed && surface.staged.buffer.is_preserved());
        let retained = surface.retained_source(changed);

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

        let placement = match surface.place_source(buffer) {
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

        if !surface.staged.buffer.is_preserved() || retained.is_some() {
            self.plan_downscale(index, buffer, next, placement_changed);
        }
        let surface = &mut self.surfaces[index];

        // Importers update the buffer-size image; park the physical one.
        surface.restore_row_crop();
        let native = surface.scaling.gpu_pixels.take().is_some();

        if let Some(mut parked) = surface.scaling.other.take() {
            parked.swap_image(surface);
            surface.image.solid_rows.clear();
            surface.image.solid_rows.resize(
                if surface.image.alpha {
                    surface.image.h as usize
                } else {
                    0
                },
                None,
            );

            if resample && native && !placement_changed && parked.pixels.is_empty() {
                // Reuse the record, never the contents of a native reader cache.
                surface.scaling.other = Some(parked);
            } else if resample && !native {
                // A changed crop/transform invalidates even a same-size image.
                // Keep resize storage only for a guaranteed full software repaint.
                let resize = placement.physical != (parked.width, parked.height)
                    && placement.crop.2 > 0
                    && placement.crop.3 > 0;
                if !placement_changed || resize {
                    surface.scaling.other = Some(parked);
                }
            }

            crate::render::hdr_surface::park(surface);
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
        surface.image.pixels = PixelStorage::default();
        surface.image.solid_rows.clear();
        surface
            .image
            .solid_rows
            .resize(height as usize, Some(color));
        surface.image.w = width;
        surface.image.h = height;
        surface.image.alpha = true;
        surface.image.ten_bit = false;
        surface.held = None;
        surface.image.hdr = None;
        surface.scaling.resample = false;
        surface.scaling.other = None;
        surface.scaling.gpu_pixels = None;
        surface.damage.add(Rect::new(0, 0, width, height));
        surface.image.solid_pixel = Some(color);
    }

    /// Size of the image importers keep of a `buffer` for surface `index`.
    pub(crate) fn import_size(&self, index: usize, buffer: (i32, i32)) -> (i32, i32) {
        let resample = self.surfaces[index].scaling.resample;
        kept_size(buffer, (self.w, self.h), resample)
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
                (surface.image.w, surface.image.h),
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
                (surface.image.w, surface.image.h),
            );
            surface.defer_resample(gpu, placement);
            return;
        }

        let _scale = crate::profile::pixels::scaling(
            surface,
            placement,
            1,
            (surface.image.w, surface.image.h),
        );
        if surface.show_row_crop(placement) {
            return;
        }

        let (width, height) = placement.physical;
        let (mut target, full) = Swapped::target(surface.scaling.other.take(), width, height);

        fill_solid_rows(surface);

        let source = Source {
            pixels: &surface.image.pixels,
            width: surface.image.w,
            height: surface.image.h,
            ten_bit: surface.image.ten_bit,
        };

        let _resample = crate::profile::surfaces::resample(surface.id);

        let mut paint = |area: Rect| {
            let _scale = stilra_trace::profile::span!("scale");
            resample(
                &source,
                &placement,
                &mut target.pixels,
                (area.x, area.y, area.w, area.h),
            );
            area
        };
        if full {
            surface.damage.clear();
            surface.damage.add(paint(Rect::new(0, 0, width, height)));
        } else {
            // Project before clipping to the damage list bounds. Bilinear
            // sampling beyond 2× needs the adjacent texel too.
            let (_, _, crop_w, crop_h) = placement.crop;
            let extend = !surface.image.ten_bit
                && (placement.fractional() || width > 2 * crop_w || height > 2 * crop_h);
            surface.damage.project(|rect| {
                paint(placement.physical_damage(if extend { rect.inset_by(-1) } else { rect }))
            });
        }

        target.swap_image(surface);
        surface.scaling.other = Some(target);
        surface.image.solid_rows.clear();
        surface.image.solid_rows.resize(
            if surface.image.alpha {
                height as usize
            } else {
                0
            },
            None,
        );
    }
}

/// The whole buffer, except that one drawn pixel for pixel loses the pixel a fractional scale
/// can round it past the `output`, so that it still fits the output exactly.
pub(crate) fn kept_size(buffer: (i32, i32), output: (i32, i32), resample: bool) -> (i32, i32) {
    let side = |length: i32, output: i32| {
        if !resample && length == output.saturating_add(1) {
            output
        } else {
            length.min(MAX_SIDE)
        }
    };

    (side(buffer.0, output.0), side(buffer.1, output.1))
}

/// Uniform rows were imported as a color only; scaling samples every texel.
fn fill_solid_rows(surface: &mut super::Surface) {
    let row_bytes = surface.image.w as usize * 4;

    if row_bytes == 0 {
        return;
    }

    for (row, solid) in surface
        .image
        .pixels
        .chunks_exact_mut(row_bytes)
        .zip(&mut surface.image.solid_rows)
    {
        if let Some(color) = solid.take() {
            row.as_chunks_mut::<4>().0.fill(color);
        }
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
