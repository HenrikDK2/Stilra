//! Backdrop blur: offscreen layers, the separable blur passes of
//! `shaders::Blur` (blur_passes.rs) and the reconstruction drawn into a
//! paint pass.
//!
//! ```ignore
//! let mut layer = uploads.layer(source)?;
//! layer.fill(source, background)?;
//! let blurred = uploads.blur(&layer.finish(), target, spec)?;
//! let mut paint = uploads.paint()?;
//! paint.blurred(&blurred, target)?;
//! ```
use super::Canvas;
use crate::prelude::*;
pub mod frosted;
mod spec;
use super::blur_kernel::Kernels;
use super::canvas::{Area, Paint};
use super::constants::VK_SUBPASS_CONTENTS_INLINE;
use super::ffi::*;
use super::hdr_pipelines::OutputPipeline;
use super::layers::{Kind, Stage};
use super::pipelines::{BLUR_PIPELINE, QUAD_VERTEX_COUNT};
pub use frosted::FrostedClient;
use stilra_sys_vulkan_resources::layers::Shown;

use super::upload::Uploads;
use crate::shaders;
use std::io::{Error, Result};
use std::ops::{Deref, DerefMut};

pub use spec::{BlurSpec, Blurred, Cells};
pub use stilra_sys_vulkan_frame::readback_state::LayerImage;

/// An offscreen paint pass in output coordinates. Draw with `Paint`
/// methods, then `finish` to sample it.
pub struct Layer<'a> {
    pub paint: Paint<'a>,
    pub image: usize,
    pub area: Area,
}

impl<'a> Deref for Layer<'a> {
    type Target = Paint<'a>;

    #[inline]
    fn deref(&self) -> &Paint<'a> {
        &self.paint
    }
}

impl DerefMut for Layer<'_> {
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.paint
    }
}

impl Layer<'_> {
    /// Ends the pass and makes the layer readable by later passes.
    pub fn finish(self) -> LayerImage {
        let canvas = self.paint.canvas;
        let command = canvas.slot.command();

        // SAFETY: `Uploads::layer` began exactly one inline subpass.
        unsafe { (canvas.graphics.functions().end_pass)(command) };
        canvas.slot.gpu_boundary("gpu-backdrop");
        // SAFETY: `command` is this canvas's recording buffer, outside a render pass.
        unsafe {
            canvas
                .effects
                .get(self.image)
                .barrier(command, Stage::Written);
        };

        // SAFETY: this pass just painted `image` over `area`.
        unsafe {
            let generation = canvas.effects.get(self.image).generation;
            LayerImage::new(self.image, self.area, generation)
        }
    }
}

/// `Canvas` methods of this module.
pub trait CanvasBlur {
    /// Whether the next frame can use the layer kept as `id`.
    fn keeps_layer(&self, id: u32) -> bool;
}

impl CanvasBlur for Canvas {
    #[inline]
    fn keeps_layer(&self, id: u32) -> bool {
        self.effects.holds(id)
    }
}

/// `Uploads` methods of this module.
pub trait UploadsBlur {
    /// Frees effect images this frame has not used, for a scene without effects.
    fn release_effects(&mut self);

    /// The last pass that reads `layer` is recorded: later layers can use its image.
    fn recycle_layer(&mut self, layer: LayerImage);

    /// Keeps `layer` for later frames as `id`, once this one is submitted. An idle canvas
    /// frees it all the same: ask [`super::Canvas::keeps_layer`] first.
    fn keep_layer(&mut self, id: u32, layer: &LayerImage);

    /// The layer of `area` kept as `id`.
    fn kept_layer(&mut self, id: u32, area: Area) -> Option<LayerImage>;

    /// Keeps the cells of `blurred` like [`Self::keep_layer`].
    fn keep_blur(&mut self, id: u32, blurred: &Blurred);

    /// The blur of `area` with `spec` kept as `id`.
    fn kept_blur(&mut self, id: u32, area: Area, spec: BlurSpec) -> Option<Blurred>;

    /// Lets go of every kept image whose id `keep` rejects.
    fn release_kept(&mut self, keep: impl Fn(u32) -> bool);

    /// Begins an offscreen layer covering output `area`. Its contents are
    /// undefined until drawn.
    fn layer(&mut self, area: Area) -> Result<Layer<'_>>;

    fn begin_layer(
        &mut self,
        area: Area,
        kind: Kind,
        hdr_params: Option<super::HdrSceneParams>,
    ) -> Result<Layer<'_>>;
}

impl UploadsBlur for Uploads<'_> {
    #[inline]
    fn release_effects(&mut self) {
        self.canvas.effects.release_idle();
    }

    #[inline]
    fn recycle_layer(&mut self, layer: LayerImage) {
        if layer.source(&self.canvas.effects).is_ok() {
            self.canvas.effects.recycle(layer.image());
        }
    }

    #[inline]
    fn keep_layer(&mut self, id: u32, layer: &LayerImage) {
        if layer.source(&self.canvas.effects).is_ok() {
            let shown = Shown::Layer(layer.area());
            self.canvas.effects.hold(id, layer.image(), shown);
        }
    }

    #[inline]
    fn kept_layer(&mut self, id: u32, area: Area) -> Option<LayerImage> {
        let image = self.canvas.effects.held(id, Shown::Layer(area))?;

        let generation = self.canvas.effects.get(image).generation;

        // SAFETY: the pool holds this image for `id` over `area`.
        Some(unsafe { LayerImage::new(image, area, generation) })
    }

    #[inline]
    fn keep_blur(&mut self, id: u32, blurred: &Blurred) {
        if let Cells::Pool(image) = blurred.source
            && blurred.pool(&self.canvas.effects, image).is_ok()
        {
            let shown = Shown::Blur {
                first: blurred.cells,
                size: blurred.size,
            };
            self.canvas.effects.hold(id, image, shown);
        }
    }

    fn kept_blur(&mut self, id: u32, area: Area, spec: BlurSpec) -> Option<Blurred> {
        let (first, last) = spec.cells(area);
        let size = [last[0] - first[0] + 1, last[1] - first[1] + 1];
        let shown = Shown::Blur { first, size };
        let image = self.canvas.effects.held(id, shown)?;

        Some(Blurred {
            source: Cells::Pool(image),
            cells: first,
            size,
            spec,
            generation: self.canvas.effects.get(image).generation,
        })
    }

    #[inline]
    fn release_kept(&mut self, keep: impl Fn(u32) -> bool) {
        self.canvas.effects.release_held(keep);
    }

    #[inline]
    fn layer(&mut self, area: Area) -> Result<Layer<'_>> {
        if let Some(params) = self.canvas.hdr_params {
            return self.hdr_layer(area, params);
        }

        self.begin_layer(area, Kind::Layer, None)
    }

    fn begin_layer(
        &mut self,
        area: Area,
        kind: Kind,
        hdr_params: Option<super::HdrSceneParams>,
    ) -> Result<Layer<'_>> {
        if area.width == 0 || area.height == 0 {
            return Err(Error::other("empty effect layer"));
        }

        let canvas = &mut *self.canvas;
        let graphics = canvas.graphics.clone();
        let image = canvas
            .effects
            .acquire(&graphics, kind, area.width, area.height)?;
        let extent = Extent2D {
            width: area.width,
            height: area.height,
        };
        let render_area = Rect2D {
            offset: Offset2D::default(),
            extent,
        };

        let effect = canvas.effects.get(image);
        let pass = effect.kind.pass(&graphics)?;
        // SAFETY: `command` is this canvas's recording buffer, outside a render pass.
        unsafe {
            effect.barrier(canvas.slot.command(), Stage::Discard);
        };

        // SAFETY: the pass and framebuffer are this canvas's own; no pass is open.
        unsafe { begin(canvas, pass, effect.storage.framebuffer(), render_area) };

        let paint = match hdr_params {
            Some(params) => Paint::new_hdr(canvas, (area.x, area.y), extent, params),
            None => Paint::new(canvas, (area.x, area.y), extent),
        };

        Ok(Layer { paint, image, area })
    }
}

/// `Paint` methods of this module.
pub trait PaintBlur {
    /// Draws the reconstructed, frosted backdrop of `blurred` into `clip`,
    /// replacing what lies there.
    fn blurred(&mut self, blurred: &Blurred, clip: Area) -> Result<()>;

    fn reconstruct(&mut self, blurred: &Blurred, client: Option<(Handle, f32, f32)>) -> Result<()>;
}

impl PaintBlur for Paint<'_> {
    #[inline]
    fn blurred(&mut self, blurred: &Blurred, clip: Area) -> Result<()> {
        self.set_area(clip, clip)?;
        self.reconstruct(blurred, None)
    }

    fn reconstruct(&mut self, blurred: &Blurred, client: Option<(Handle, f32, f32)>) -> Result<()> {
        if let Some(params) = self.hdr_scene {
            return self.reconstruct_hdr(params, blurred, client);
        }

        let mut push = shaders::Blur {
            dst_origin: [self.origin.0, self.origin.1],
            src_origin: blurred.cells,
            src_size: blurred.size,
            ..push(blurred.spec, 2, &mut self.canvas.effects.kernels)
        };

        let set = match blurred.source {
            Cells::Pool(index) => blurred.pool(&self.canvas.effects, index)?.storage.set(),
            Cells::Cache(id) => {
                let cache = self.canvas.effects.cached(id).filter(|cache| {
                    cache.complete() && cache.cells == blurred.cells && cache.size == blurred.size
                });
                cache
                    .ok_or_else(|| Error::other("dropped blur cache"))?
                    .image
                    .storage
                    .set()
            }
        };

        // Reconstruction has no kernel pass. Its unused weights carry opacity.
        let (client_set, opacity, client_opacity) = client.unwrap_or_default();
        if client.is_some() {
            push.ratio = opacity;
            push.norm = client_opacity;
        }
        let (pipeline, layout) = {
            let graphics = &self.canvas.graphics;
            if client.is_some() {
                (
                    graphics.output_pipeline(OutputPipeline::Frosted)?,
                    graphics.hdr().two_set_layout(),
                )
            } else {
                (graphics.pipelines()[BLUR_PIPELINE], graphics.layout())
            }
        };

        // SAFETY: a pass is active. Set zero samples finished cells, and
        // only the two-set layout reads the uploaded client at set one.
        // Both fragment push ranges accept the same BLUR constants.
        unsafe {
            self.bind_pipeline(pipeline);
            let command = self.canvas.slot.command();
            if client.is_some() {
                let sets = [set, client_set];
                let graphics = &self.canvas.graphics;
                graphics.bind_sets(command, layout, &sets);
                self.invalidate_sets();
            } else {
                self.bind_set(layout, set);
            }

            let graphics = &self.canvas.graphics;
            graphics.push_fragment(command, layout, &push);
            (graphics.functions().draw)(command, QUAD_VERTEX_COUNT, 1, 0, 0);
        }

        Ok(())
    }
}

/// Push constants of `pass` for `spec`; origins and sizes are zero.
pub fn push(spec: BlurSpec, pass: i32, kernels: &mut Kernels) -> shaders::Blur {
    let (ratio, norm) = kernels.get(spec.sigma, spec.reach);

    shaders::Blur {
        dst_origin: [0; 2],
        src_origin: [0; 2],
        src_size: [0; 2],
        scale: spec.scale,
        ratio,
        reach: spec.reach,
        pass,
        frost: i32::from(spec.frost),
        norm,
        src_offset: [0; 2],
    }
}

/// Begins `pass` on `framebuffer` over `render_area`.
/// # Safety
/// `framebuffer` is compatible with `pass`, both live on `canvas`'s device, and the
/// slot records outside a render pass.
pub unsafe fn begin(
    canvas: &super::Canvas,
    pass: Handle,
    framebuffer: Handle,
    render_area: Rect2D,
) {
    canvas.flush_uploads();

    let graphics = &canvas.graphics;

    let info = RenderPassBeginInfo {
        render_pass: pass,
        framebuffer,
        render_area,
        ..Default::default()
    };

    // SAFETY: callers record outside any pass, with a render area inside the
    // framebuffer; effect passes load without clears.
    unsafe {
        (graphics.functions().begin_pass)(canvas.slot.command(), &info, VK_SUBPASS_CONTENTS_INLINE)
    };
}
