//! Separable blur passes of `shaders::Blur` into frame images or into
//! caches kept across frames.
//!
//! A cache holds the blurred grid cells of one effect area. Callers write
//! the cells under changed backdrop with `blur_into` and draw the rest from
//! `cached` without filtering again.
mod record;
use super::blur::{BlurSpec, Blurred, Cells, LayerImage, begin, push};
use super::canvas::{Area, Canvas};
use super::ffi::*;
use super::layers::{EffectImage, Kind, Stage};
use super::pipelines::{QUAD_VERTEX_COUNT, VK_PIPELINE_BIND_POINT_GRAPHICS};
use record::{image_ref, origin_area, record, vertical};

use super::upload::Uploads;
use crate::shaders;
use std::io::{Error, Result};

pub mod input;
use input::Input;

/// `Uploads` methods of this module.
pub trait UploadsBlurPasses {
    /// Blurs `layer` on the output-aligned grid of `spec` for output
    /// `target`. The layer must cover `target` plus the grid halo, clipped
    /// to the bounds that samples clamp into.
    fn blur(&mut self, layer: &LayerImage, target: Area, spec: BlurSpec) -> Result<Blurred>;

    /// Makes blur cache `id` hold the cells that reconstructing output
    /// `area` reads. Returns true when they are new: every cell must then be
    /// written with `blur_into` before `cached` is drawn.
    fn blur_cache(&mut self, id: u32, area: Area, spec: BlurSpec) -> Result<bool>;

    fn write_cache(
        &mut self,
        id: u32,
        layer: Input<'_>,
        target: Area,
        spec: BlurSpec,
    ) -> Result<()>;

    /// The cells of cache `id`, drawn with the frost of `spec`.
    fn cached(&self, id: u32, spec: BlurSpec) -> Option<Blurred>;

    /// Frees blur caches whose id `keep` rejects, once this frame completes.
    fn retain_blur_caches(&mut self, keep: impl Fn(u32) -> bool);

    /// Records pass 0, the horizontal kernel for `size` cells from `first`
    /// plus `reach` rows above and below, after the cell averages it reads.
    fn horizontal(
        &mut self,
        layer: Input<'_>,
        first: [i32; 2],
        size: [i32; 2],
        spec: BlurSpec,
    ) -> Result<usize>;

    /// Records pass 3, one average per grid cell that pass 0 reads: `size`
    /// cells from `first` plus `reach` on every side. Returns the pool index pass 0
    /// samples with its source origin and size. At scale 1 a cell is one
    /// pixel, so pass 0 reads the layer itself.
    fn cells(
        &mut self,
        layer: Input<'_>,
        first: [i32; 2],
        size: [i32; 2],
        spec: BlurSpec,
    ) -> Result<(usize, [i32; 2], [i32; 2])>;
}

impl UploadsBlurPasses for Uploads<'_> {
    fn blur(&mut self, layer: &LayerImage, target: Area, spec: BlurSpec) -> Result<Blurred> {
        if !spec.valid(target) {
            return Err(Error::other("invalid blur"));
        }

        let (first, last) = spec.cells(target);
        let size = [last[0] - first[0] + 1, last[1] - first[1] + 1];
        let horizontal = self.horizontal(Input::Layer(layer), first, size, spec)?;

        let canvas = &mut *self.canvas;
        let graphics = canvas.graphics.clone();
        let image =
            canvas
                .effects
                .acquire(&graphics, Kind::Float, size[0] as u32, size[1] as u32)?;
        let source = canvas.effects.get(horizontal).storage.set();
        let push = vertical(
            first,
            first,
            size,
            push(spec, 1, &mut canvas.effects.kernels),
        );

        // SAFETY: the source set samples another pool image, written and barriered above.
        unsafe {
            record(
                canvas,
                image_ref(canvas, image),
                origin_area(size),
                source,
                &push,
                Stage::Discard,
            )
        };
        canvas.slot.gpu_boundary("gpu-blur-vertical");
        canvas.effects.recycle(horizontal);

        Ok(Blurred {
            source: Cells::Pool(image),
            cells: first,
            size,
            spec,
            frame: canvas.effects.stamp(),
        })
    }

    fn blur_cache(&mut self, id: u32, area: Area, spec: BlurSpec) -> Result<bool> {
        if !spec.valid(area) {
            return Err(Error::other("invalid blur cache"));
        }

        let (first, last) = spec.cells(area);
        let size = [last[0] - first[0] + 1, last[1] - first[1] + 1];
        let graphics = self.canvas.graphics.clone();

        let fresh = self.canvas.effects.cache(&graphics, id, first, size)?;
        let cache = self.canvas.effects.cached_mut(id).expect("just allocated");
        if cache.kernel != Some(spec.kernel()) {
            cache.kernel = Some(spec.kernel());
            cache.written = false;
        }
        Ok(fresh || !cache.complete())
    }

    fn write_cache(
        &mut self,
        id: u32,
        layer: Input<'_>,
        target: Area,
        spec: BlurSpec,
    ) -> Result<()> {
        if !spec.valid(target) {
            return Err(Error::other("invalid blur"));
        }

        let (first, last) = spec.cells(target);
        let size = [last[0] - first[0] + 1, last[1] - first[1] + 1];
        let cache = self
            .canvas
            .effects
            .cached(id)
            .ok_or_else(|| Error::other("unknown blur cache"))?;
        if cache.kernel != Some(spec.kernel()) {
            return Err(Error::other("blur kernel differs from cache"));
        }
        let horizontal = self.horizontal(layer, first, size, spec)?;

        let canvas = &mut *self.canvas;
        let source = canvas.effects.get(horizontal).storage.set();
        let base = push(spec, 1, &mut canvas.effects.kernels);
        let cache = canvas
            .effects
            .cached(id)
            .ok_or_else(|| Error::other("unknown blur cache"))?;
        let offset = [first[0] - cache.cells[0], first[1] - cache.cells[1]];
        let inside =
            (0..2).all(|axis| offset[axis] >= 0 && offset[axis] + size[axis] <= cache.size[axis]);

        if !inside {
            return Err(Error::other("blur target outside its cache"));
        }

        let area = Rect2D {
            offset: Offset2D {
                x: offset[0],
                y: offset[1],
            },
            extent: Extent2D {
                width: size[0] as u32,
                height: size[1] as u32,
            },
        };

        let stage = if cache.written {
            Stage::Preserve
        } else {
            Stage::Discard
        };
        let push = vertical(cache.cells, first, size, base);

        // SAFETY: the source set samples another pool image, written and barriered above.
        unsafe { record(canvas, &cache.image, area, source, &push, stage) };
        canvas.slot.gpu_boundary("gpu-blur-vertical");
        canvas.effects.recycle(horizontal);
        let cache = canvas.effects.cached_mut(id).expect("cached above");
        cache.record_write(offset, size);

        Ok(())
    }

    fn cached(&self, id: u32, spec: BlurSpec) -> Option<Blurred> {
        let cache = self.canvas.effects.cached(id)?;

        // Reconstruction may select plain sampling of already smoothed cells.
        let cached = cache.kernel?;
        let requested = spec.kernel();
        (cache.complete()
            && (!requested.smooth || cached.smooth)
            && cached.scale == requested.scale
            && cached.sigma_bits == requested.sigma_bits
            && cached.reach == requested.reach)
            .then_some(Blurred {
                source: Cells::Cache(id),
                cells: cache.cells,
                size: cache.size,
                spec,
                frame: self.canvas.effects.stamp(),
            })
    }

    #[inline]
    fn retain_blur_caches(&mut self, keep: impl Fn(u32) -> bool) {
        self.canvas.effects.retain_caches(keep);
    }

    fn horizontal(
        &mut self,
        layer: Input<'_>,
        first: [i32; 2],
        size: [i32; 2],
        spec: BlurSpec,
    ) -> Result<usize> {
        let (source, src_origin, src_size) = self.cells(layer, first, size, spec)?;
        let rows = [size[0], size[1] + 2 * spec.reach];
        let canvas = &mut *self.canvas;
        let graphics = canvas.graphics.clone();
        let image =
            canvas
                .effects
                .acquire(&graphics, Kind::Float, rows[0] as u32, rows[1] as u32)?;
        let push = shaders::Blur {
            dst_origin: [first[0], first[1] - spec.reach],
            src_origin,
            src_size,
            ..push(spec, 0, &mut canvas.effects.kernels)
        };

        // SAFETY: the source set samples another pool image, written and barriered above.
        unsafe {
            record(
                canvas,
                image_ref(canvas, image),
                origin_area(rows),
                canvas.effects.get(source).storage.set(),
                &push,
                Stage::Discard,
            )
        };
        canvas.slot.gpu_boundary("gpu-blur-horizontal");

        // At scale one we borrowed the layer itself, not a private scratch image.
        if spec.scale != 1 {
            canvas.effects.recycle(source);
        }

        Ok(image)
    }

    fn cells(
        &mut self,
        layer: Input<'_>,
        first: [i32; 2],
        size: [i32; 2],
        spec: BlurSpec,
    ) -> Result<(usize, [i32; 2], [i32; 2])> {
        let canvas = &mut *self.canvas;
        let (source, area, src_offset) = match layer {
            Input::Layer(layer) => {
                let area = layer.area();
                let source = layer.source(&canvas.effects)?;
                if spec.scale == 1 {
                    return Ok((
                        layer.image(),
                        [area.x, area.y],
                        [area.width as i32, area.height as i32],
                    ));
                }
                (source.storage.set(), area, [0; 2])
            }
            Input::Texture { set, area, offset } => (set, area, offset),
        };

        let origin = [first[0] - spec.reach, first[1] - spec.reach];
        let cells = [size[0] + 2 * spec.reach, size[1] + 2 * spec.reach];
        let graphics = canvas.graphics.clone();
        let image =
            canvas
                .effects
                .acquire(&graphics, Kind::Float, cells[0] as u32, cells[1] as u32)?;
        let push = shaders::Blur {
            dst_origin: origin,
            src_origin: [area.x, area.y],
            src_size: [area.width as i32, area.height as i32],
            src_offset,
            ..push(
                spec,
                if spec.smooth && spec.scale == 4 { 4 } else { 3 },
                &mut canvas.effects.kernels,
            )
        };

        // SAFETY: the source set samples another pool image, written and barriered above.
        unsafe {
            record(
                canvas,
                image_ref(canvas, image),
                origin_area(cells),
                source,
                &push,
                Stage::Discard,
            )
        };
        canvas.slot.gpu_boundary("gpu-blur-downsample");

        Ok((image, origin, cells))
    }
}
