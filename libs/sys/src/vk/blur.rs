//! Backdrop blur: offscreen layers, the separable blur passes of
//! `shaders::Blur` and the reconstruction drawn into a paint pass.
//!
//! ```ignore
//! let mut layer = uploads.layer(source)?;
//! layer.fill(source, background)?;
//! let blurred = uploads.blur(layer.finish(), target, spec)?;
//! let mut paint = uploads.paint();
//! paint.blurred(&blurred, target)?;
//! ```
use super::canvas::{Area, Paint};
use super::ffi::*;
use super::layers::Kind;
use super::pipelines::{
    BLUR_PIPELINE, QUAD_VERTEX_COUNT, VK_PIPELINE_BIND_POINT_GRAPHICS, VK_SHADER_STAGE_FRAGMENT_BIT,
};

use super::upload::Uploads;
use crate::shaders;
use std::io::{Error, Result};
use std::ops::{Deref, DerefMut};
use std::ptr::{from_ref, null};

/// `VK_SUBPASS_CONTENTS_INLINE` from vulkan_core.h.
const VK_SUBPASS_CONTENTS_INLINE: u32 = 0;

/// Blur grid and frost of one effect; the grid follows the wm's effects/blur.rs.
#[derive(Clone, Copy)]
pub struct BlurSpec {
    /// Output pixels per grid cell.
    pub scale: i32,
    /// Gaussian sigma in cells.
    pub sigma: f32,
    /// Kernel half-width in cells.
    pub reach: i32,
    /// Frost strength in percent.
    pub frost: u8,
}

/// A finished backdrop layer. Valid for the frame that recorded it.
#[must_use]
pub struct LayerImage {
    image: usize,
    area: Area,
}

/// Blurred backdrop for one output area, drawn by `Paint::blurred`. Valid
/// for the frame that recorded it.
#[derive(Clone, Copy)]
pub struct Blurred {
    image: usize,
    /// Grid cell of image texel (0, 0).
    cells: [i32; 2],
    size: [i32; 2],
    spec: BlurSpec,
}

/// An offscreen paint pass in output coordinates. Draw with `Paint`
/// methods, then `finish` to sample it.
pub struct Layer<'a> {
    paint: Paint<'a>,
    image: usize,
    area: Area,
}

impl<'a> Deref for Layer<'a> {
    type Target = Paint<'a>;

    fn deref(&self) -> &Paint<'a> {
        &self.paint
    }
}

impl DerefMut for Layer<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.paint
    }
}

impl Layer<'_> {
    /// Ends the pass and makes the layer readable by later passes.
    pub fn finish(self) -> LayerImage {
        let canvas = self.paint.canvas;
        let command = canvas.slot.command;

        // SAFETY: `Uploads::layer` began exactly one inline subpass.
        unsafe { (canvas.target.graphics.functions.end_pass)(command) };
        canvas.effects.get(self.image).barrier(command, true);

        LayerImage {
            image: self.image,
            area: self.area,
        }
    }
}

impl super::Canvas {
    /// Bytes held by effect images.
    pub fn effect_bytes(&self) -> usize {
        self.effects.bytes()
    }
}

impl Uploads<'_> {
    /// Frees effect images this frame has not used, for a scene without effects.
    pub fn release_effects(&mut self) {
        self.canvas.effects.release_idle();
    }

    /// Begins an offscreen layer covering output `area`. Its contents are
    /// undefined until drawn.
    pub fn layer(&mut self, area: Area) -> Result<Layer<'_>> {
        if area.width == 0 || area.height == 0 {
            return Err(Error::other("empty effect layer"));
        }

        let canvas = &mut *self.canvas;
        let graphics = canvas.target.graphics.clone();
        let image = canvas
            .effects
            .acquire(&graphics, Kind::Layer, area.width, area.height)?;
        let extent = Extent2D {
            width: area.width,
            height: area.height,
        };

        begin(canvas, image, extent);

        Ok(Layer {
            paint: Paint {
                canvas,
                origin: (area.x, area.y),
                extent,
            },
            image,
            area,
        })
    }

    /// Blurs `layer` on the output-aligned grid of `spec` for output
    /// `target`. The layer must cover `target` plus the grid halo, clipped
    /// to the bounds that samples clamp into.
    pub fn blur(&mut self, layer: LayerImage, target: Area, spec: BlurSpec) -> Result<Blurred> {
        let scale = spec.scale;

        if scale < 1 || spec.reach < 0 || target.width == 0 || target.height == 0 {
            return Err(Error::other("invalid blur"));
        }

        // Cells under the target, plus the next one for reconstruction.
        let first = [target.x.div_euclid(scale), target.y.div_euclid(scale)];
        let last = [
            (target.x + target.width as i32 - 1).div_euclid(scale) + 1,
            (target.y + target.height as i32 - 1).div_euclid(scale) + 1,
        ];
        let size = [last[0] - first[0] + 1, last[1] - first[1] + 1];
        let rows = size[1] + 2 * spec.reach;
        let layer_set = self.canvas.effects.get(layer.image).set;

        let horizontal = self.blur_pass(
            layer_set,
            [size[0], rows],
            shaders::Blur {
                dst_origin: [first[0], first[1] - spec.reach],
                src_origin: [layer.area.x, layer.area.y],
                src_size: [layer.area.width as i32, layer.area.height as i32],
                ..push(spec, 0)
            },
        )?;

        let horizontal_set = self.canvas.effects.get(horizontal).set;
        let vertical = self.blur_pass(
            horizontal_set,
            size,
            shaders::Blur {
                dst_origin: first,
                src_origin: [first[0], first[1] - spec.reach],
                src_size: [size[0], rows],
                ..push(spec, 1)
            },
        )?;

        Ok(Blurred {
            image: vertical,
            cells: first,
            size,
            spec,
        })
    }

    /// Records one blur pass from `source` into a fresh float image of `size`.
    fn blur_pass(&mut self, source: Handle, size: [i32; 2], push: shaders::Blur) -> Result<usize> {
        let canvas = &mut *self.canvas;
        let graphics = canvas.target.graphics.clone();
        let extent = Extent2D {
            width: size[0] as u32,
            height: size[1] as u32,
        };

        let image = canvas
            .effects
            .acquire(&graphics, Kind::Float, extent.width, extent.height)?;
        let command = canvas.slot.command;
        let functions = &graphics.functions;

        begin(canvas, image, extent);

        let viewport = Viewport {
            width: extent.width as f32,
            height: extent.height as f32,
            max_depth: 1.0,
            ..Default::default()
        };

        let scissor = Rect2D {
            offset: Offset2D::default(),
            extent,
        };

        // SAFETY: the float pass is active on this image's framebuffer; the
        // source set samples a different image already written and barriered;
        // the push matches the BLUR layout range.
        unsafe {
            (functions.viewport)(command, 0, 1, &viewport);
            (functions.scissor)(command, 0, 1, &scissor);
            (functions.bind_pipeline)(
                command,
                VK_PIPELINE_BIND_POINT_GRAPHICS,
                graphics.float_blur,
            );
            (functions.bind_set)(
                command,
                VK_PIPELINE_BIND_POINT_GRAPHICS,
                graphics.layout,
                0,
                1,
                &source,
                0,
                null(),
            );
            (functions.push)(
                command,
                graphics.layout,
                VK_SHADER_STAGE_FRAGMENT_BIT,
                0,
                size_of::<shaders::Blur>() as u32,
                from_ref(&push).cast(),
            );
            (functions.draw)(command, QUAD_VERTEX_COUNT, 1, 0, 0);
            (functions.end_pass)(command);
        }

        canvas.effects.get(image).barrier(command, true);

        Ok(image)
    }
}

impl Paint<'_> {
    /// Draws the reconstructed, frosted backdrop of `blurred` into `clip`,
    /// replacing what lies there.
    pub fn blurred(&mut self, blurred: &Blurred, clip: Area) -> Result<()> {
        self.set_area(clip, clip)?;

        let canvas = &self.canvas;
        let graphics = &canvas.target.graphics;
        let functions = &graphics.functions;
        let command = canvas.slot.command;
        let set = canvas.effects.get(blurred.image).set;
        let push = shaders::Blur {
            dst_origin: [self.origin.0, self.origin.1],
            src_origin: blurred.cells,
            src_size: blurred.size,
            ..push(blurred.spec, 2)
        };

        // SAFETY: a pass is active; the set samples a finished blur image of
        // this frame, and the push matches the BLUR layout range.
        unsafe {
            (functions.bind_pipeline)(
                command,
                VK_PIPELINE_BIND_POINT_GRAPHICS,
                graphics.pipelines[BLUR_PIPELINE],
            );
            (functions.bind_set)(
                command,
                VK_PIPELINE_BIND_POINT_GRAPHICS,
                graphics.layout,
                0,
                1,
                &set,
                0,
                null(),
            );
            (functions.push)(
                command,
                graphics.layout,
                VK_SHADER_STAGE_FRAGMENT_BIT,
                0,
                size_of::<shaders::Blur>() as u32,
                from_ref(&push).cast(),
            );
            (functions.draw)(command, QUAD_VERTEX_COUNT, 1, 0, 0);
        }

        Ok(())
    }
}

/// Push constants of `pass` for `spec`; origins and sizes are zero.
fn push(spec: BlurSpec, pass: i32) -> shaders::Blur {
    shaders::Blur {
        dst_origin: [0; 2],
        src_origin: [0; 2],
        src_size: [0; 2],
        scale: spec.scale,
        sigma: spec.sigma,
        reach: spec.reach,
        pass,
        frost: i32::from(spec.frost),
    }
}

/// Discards `image` and begins its kind's render pass over `extent` from (0, 0).
fn begin(canvas: &super::Canvas, image: usize, extent: Extent2D) {
    let image = canvas.effects.get(image);
    let graphics = &canvas.target.graphics;
    let command = canvas.slot.command;

    image.barrier(command, false);

    let pass = RenderPassBeginInfo {
        render_pass: image.kind.pass(graphics),
        framebuffer: image.framebuffer,
        render_area: Rect2D {
            offset: Offset2D::default(),
            extent,
        },
        ..Default::default()
    };

    // SAFETY: outside any pass; the render area lies inside the image's
    // framebuffer, and the pass loads without clears.
    unsafe { (graphics.functions.begin_pass)(command, &pass, VK_SUBPASS_CONTENTS_INLINE) };
}
