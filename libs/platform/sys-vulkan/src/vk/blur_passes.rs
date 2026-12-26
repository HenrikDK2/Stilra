//! Separable blur passes of `shaders::Blur` into frame images or into
//! caches kept across frames.
//!
//! A cache holds the blurred grid cells of one effect area. Callers write
//! the cells under changed backdrop with `blur_into` and draw the rest from
//! `cached` without filtering again.
use super::blur::{BlurSpec, Blurred, Cells, LayerImage, begin, push};
use super::canvas::{Area, Canvas};
use super::ffi::*;
use super::layers::{EffectImage, Kind, Stage};
use super::pipelines::{QUAD_VERTEX_COUNT, VK_PIPELINE_BIND_POINT_GRAPHICS};

use super::upload::Uploads;
use crate::shaders;
use std::io::{Error, Result};

mod coverage;
mod input;
use input::Input;

impl Uploads<'_> {
    /// Blurs `layer` on the output-aligned grid of `spec` for output
    /// `target`. The layer must cover `target` plus the grid halo, clipped
    /// to the bounds that samples clamp into.
    pub fn blur(&mut self, layer: &LayerImage, target: Area, spec: BlurSpec) -> Result<Blurred> {
        if !spec.valid(target) {
            return Err(Error::other("invalid blur"));
        }

        let (first, last) = spec.cells(target);
        let size = [last[0] - first[0] + 1, last[1] - first[1] + 1];
        let horizontal = self.horizontal(Input::Layer(layer), first, size, spec)?;

        let canvas = &mut *self.canvas;
        let graphics = canvas.target.graphics.clone();
        let image =
            canvas
                .effects
                .acquire(&graphics, Kind::Float, size[0] as u32, size[1] as u32)?;
        let source = canvas.effects.get(horizontal).storage.set;
        let push = vertical(
            first,
            first,
            size,
            push(spec, 1, &mut canvas.effects.kernels),
        );

        record(
            canvas,
            image_ref(canvas, image),
            origin_area(size),
            source,
            &push,
            Stage::Discard,
        );
        canvas.slot.gpu_boundary("gpu-blur-vertical");
        canvas.effects.recycle(horizontal);

        Ok(Blurred {
            source: Cells::Pool(image),
            cells: first,
            size,
            spec,
        })
    }

    /// Makes blur cache `id` hold the cells that reconstructing output
    /// `area` reads. Returns true when they are new: every cell must then be
    /// written with `blur_into` before `cached` is drawn.
    pub fn blur_cache(&mut self, id: u32, area: Area, spec: BlurSpec) -> Result<bool> {
        if !spec.valid(area) {
            return Err(Error::other("invalid blur cache"));
        }

        let (first, last) = spec.cells(area);
        let size = [last[0] - first[0] + 1, last[1] - first[1] + 1];
        let graphics = self.canvas.target.graphics.clone();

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
        let source = canvas.effects.get(horizontal).storage.set;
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

        record(canvas, &cache.image, area, source, &push, stage);
        canvas.slot.gpu_boundary("gpu-blur-vertical");
        canvas.effects.recycle(horizontal);
        let cache = canvas.effects.cached_mut(id).expect("cached above");
        cache.record_write(offset, size);

        Ok(())
    }

    /// The cells of cache `id`, drawn with the frost of `spec`.
    pub fn cached(&self, id: u32, spec: BlurSpec) -> Option<Blurred> {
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
            })
    }

    /// Frees blur caches whose id `keep` rejects, once this frame completes.
    pub fn retain_blur_caches(&mut self, keep: impl Fn(u32) -> bool) {
        self.canvas.effects.retain_caches(keep);
    }

    /// Records pass 0, the horizontal kernel for `size` cells from `first`
    /// plus `reach` rows above and below, after the cell averages it reads.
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
        let graphics = canvas.target.graphics.clone();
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

        record(
            canvas,
            image_ref(canvas, image),
            origin_area(rows),
            canvas.effects.get(source).storage.set,
            &push,
            Stage::Discard,
        );
        canvas.slot.gpu_boundary("gpu-blur-horizontal");

        // At scale one we borrowed the layer itself, not a private scratch image.
        if spec.scale != 1 {
            canvas.effects.recycle(source);
        }

        Ok(image)
    }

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
    ) -> Result<(usize, [i32; 2], [i32; 2])> {
        let canvas = &mut *self.canvas;
        let (source, area, src_offset) = match layer {
            Input::Layer(layer) => {
                let area = layer.area;
                if spec.scale == 1 {
                    return Ok((
                        layer.image,
                        [area.x, area.y],
                        [area.width as i32, area.height as i32],
                    ));
                }
                (canvas.effects.get(layer.image).storage.set, area, [0; 2])
            }
            Input::Texture { set, area, offset } => (set, area, offset),
        };

        let origin = [first[0] - spec.reach, first[1] - spec.reach];
        let cells = [size[0] + 2 * spec.reach, size[1] + 2 * spec.reach];
        let graphics = canvas.target.graphics.clone();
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

        record(
            canvas,
            image_ref(canvas, image),
            origin_area(cells),
            source,
            &push,
            Stage::Discard,
        );
        canvas.slot.gpu_boundary("gpu-blur-downsample");

        Ok((image, origin, cells))
    }
}

/// Pass 1 push constants: `size` cells from `first`, written into an
/// image whose texel (0, 0) is cell `origin`.
fn vertical(
    origin: [i32; 2],
    first: [i32; 2],
    size: [i32; 2],
    base: shaders::Blur,
) -> shaders::Blur {
    shaders::Blur {
        dst_origin: origin,
        src_origin: [first[0], first[1] - base.reach],
        src_size: [size[0], size[1] + 2 * base.reach],
        ..base
    }
}

fn image_ref(canvas: &Canvas, index: usize) -> &EffectImage {
    canvas.effects.get(index)
}

fn origin_area(size: [i32; 2]) -> Rect2D {
    Rect2D {
        offset: Offset2D::default(),
        extent: Extent2D {
            width: size[0] as u32,
            height: size[1] as u32,
        },
    }
}

/// Records one float pass over `area` of `image`, sampling `source`. The
/// viewport spans the whole image, so fragment coordinates are texels.
fn record(
    canvas: &Canvas,
    image: &EffectImage,
    area: Rect2D,
    source: Handle,
    push: &shaders::Blur,
    stage: Stage,
) {
    let graphics = &canvas.target.graphics;
    let functions = &graphics.functions;
    let command = canvas.slot.command;

    image.barrier(command, stage);
    begin(
        canvas,
        image.kind.pass(graphics),
        image.storage.framebuffer,
        area,
    );

    let viewport = Viewport {
        width: image.width as f32,
        height: image.height as f32,
        max_depth: 1.0,
        ..Default::default()
    };

    // SAFETY: the float pass is active on this image's framebuffer and the
    // scissor equals its render area; the source set samples another image
    // already written and barriered; the push matches the BLUR layout range.
    unsafe {
        (functions.viewport)(command, 0, 1, &viewport);
        (functions.scissor)(command, 0, 1, &area);
        (functions.bind_pipeline)(
            command,
            VK_PIPELINE_BIND_POINT_GRAPHICS,
            graphics.float_blur,
        );
        graphics.bind_sets(command, graphics.layout, &[source]);
        graphics.push_fragment(command, graphics.layout, push);
        (functions.draw)(command, QUAD_VERTEX_COUNT, 1, 0, 0);
        (functions.end_pass)(command);
    }

    image.barrier(command, Stage::Written);
}
