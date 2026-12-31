//! SDR shadows of HDR surface images drawn on the GPU: SHADOW converts a
//! sampled dma-buf (`Uploads::dmabuf`) or an uploaded texture into a BGRA8
//! surface texture that the scene then draws like an uploaded one.
use super::blur::begin;
use super::canvas::{Area, Paint};
use super::ffi::*;
use super::hdr_pipelines::OutputPipeline;
use super::pipelines::{QUAD_VERTEX_COUNT, VK_PIPELINE_BIND_POINT_GRAPHICS};
use super::texture::Texture;
use super::{Canvas, Uploads};
use crate::shaders;
use std::io::{Error, Result};
use std::rc::Rc;

// In stepped COLOR and SHADOW draws, rows[0..3].w carry width, height
// and origin x. The remaining origin y travels in dst.w (texel.glsl).
const _: () = {
    use crate::shaders::Color;
    assert!(std::mem::offset_of!(Color, src_tf) == 92);
    assert!(std::mem::offset_of!(Color, dst_tf) == 108);
    assert!(size_of::<Color>() == 128);
};

/// Samples a ten-bit source the way CPU resampling does.
pub trait SteppedColor: Sized {
    /// Shows the whole source scaled to `area` of the frame, each pixel taking the texel
    /// that CPU resampling picks for ten-bit images (`texel.glsl`), without filtering.
    fn stepped(self, area: Area) -> Self;
}

impl SteppedColor for shaders::Color {
    fn stepped(mut self, area: Area) -> Self {
        // Whole numbers of this size are exact in f32. DISPLAY, the only shader that gives
        // these lanes another meaning, never takes a scaled source.
        self.rows[0][3] = area.width as f32;
        self.rows[1][3] = area.height as f32;
        self.rows[2][3] = area.x as f32;
        self.dst[3] = area.y as f32;
        self
    }
}

/// The same for an attachment whose top-left pixel is at `origin` of the frame.
pub(super) fn seen_from(mut color: shaders::Color, origin: (i32, i32)) -> shaders::Color {
    if color.rows[0][3] > 0. {
        color.rows[2][3] -= origin.0 as f32;
        color.dst[3] -= origin.1 as f32;
    }

    color
}

impl Uploads<'_> {
    /// Makes `id` a render target of `width` × `height` texels for `convert`.
    /// Returns true when it replaced the texture, whose texels are then undefined.
    pub fn shadow_target(&mut self, id: u32, width: u32, height: u32) -> Result<bool> {
        let canvas = &mut self.canvas;

        if canvas.textures.get(&id).is_some_and(|texture| {
            texture.is_target(width, height) && texture.downscaled().is_none()
        }) {
            return Ok(false);
        }

        canvas.remove_texture(id);

        let texture = Texture::target(canvas.graphics.clone(), width, height)?;
        // SAFETY: the slot's command buffer is recording and no render pass is open.
        unsafe { texture.initialize(canvas.slot.command(), canvas.recording) };
        canvas.created.push(id);
        canvas.textures.insert(id, Rc::new(texture));

        Ok(true)
    }

    /// Prepare a BGRA render target for a direct upload of prefiltered pixels.
    /// The caller writes the complete physical image before submission. Record
    /// the source size for pending native commits read back before the next draw.
    pub fn downscale_target(
        &mut self,
        id: u32,
        buffer: (u32, u32),
        physical: (u32, u32),
    ) -> Result<()> {
        self.shadow_target(id, physical.0, physical.1)?;
        self.canvas.textures[&id].set_downscaled(buffer);
        Ok(())
    }

    /// Frees render target `id` (`shadow_target`), whose shadow nothing shows.
    /// Other textures of `id` stay.
    pub fn release_shadow_target(&mut self, id: u32) {
        let canvas = &mut self.canvas;

        if canvas
            .textures
            .get(&id)
            .is_some_and(|texture| !texture.framebuffer().is_null())
        {
            canvas.remove_texture(id);
        }
    }

    /// Overwrites render target `target` (`shadow_target`) with `source`, a
    /// dma-buf this frame samples or an uploaded texture, converted by SHADOW
    /// with `transform` and stretched over the whole target.
    pub fn convert(&mut self, source: u32, target: u32, transform: &shaders::Color) -> Result<()> {
        self.convert_in(source, target, None, transform)
    }

    /// Like `convert`, with `source` stretched over `area` of the target, which must cover
    /// it all (`None`: exactly) and clips it.
    pub fn convert_in(
        &mut self,
        source: u32,
        target: u32,
        area: Option<Area>,
        transform: &shaders::Color,
    ) -> Result<()> {
        let canvas = &mut self.canvas;
        let texture = canvas
            .textures
            .get(&target)
            .filter(|texture| !texture.framebuffer().is_null())
            .cloned()
            .ok_or_else(|| Error::other("unknown shadow target"))?;

        draw(
            canvas,
            source,
            (&texture, area),
            OutputPipeline::Shadow,
            transform,
        )
    }
}

/// Descriptor set of `source`: a dma-buf this frame samples or an uploaded texture.
fn source_set(canvas: &Canvas, source: u32) -> Result<Handle> {
    match canvas.dmabufs.binding(source) {
        Some(binding) => Ok(binding.set),
        None => canvas
            .textures
            .get(&source)
            .map(|texture| texture.set(canvas.recording))
            .ok_or_else(|| Error::other("unknown shadow source")),
    }
}

/// Records SHADOW pipeline `kind` drawing `source` over `area` (all when none) of render
/// target `texture`, with the barriers around its pass. Call outside a render pass.
pub(super) fn draw(
    canvas: &mut Canvas,
    source: u32,
    (texture, area): (&Texture, Option<Area>),
    kind: OutputPipeline,
    transform: &shaders::Color,
) -> Result<()> {
    if canvas.dmabufs.binding(source).is_none()
        && canvas
            .textures
            .get(&source)
            .is_some_and(|input| std::ptr::eq(input.as_ref(), texture))
    {
        return Err(Error::other("shadow source aliases the render target"));
    }
    let set = source_set(canvas, source)?;
    let recording = canvas.recording;
    let [width, height] = texture.size();
    let graphics = canvas.graphics.clone();
    let pipeline = graphics.output_pipeline(kind)?;
    let pass = match kind {
        OutputPipeline::ShadowPq => graphics.hdr().pass(),
        _ => graphics.layer_pass(),
    };
    let command = canvas.slot.command();
    let extent = Extent2D { width, height };

    // SAFETY: `command` is recording outside a render pass; the target is initialized.
    unsafe { texture.attachment_barrier(command, recording, true) };
    begin(
        canvas,
        pass,
        texture.framebuffer(),
        Rect2D {
            offset: Offset2D::default(),
            extent,
        },
    );

    let whole = Area {
        x: 0,
        y: 0,
        width,
        height,
    };
    let mut paint = Paint::new(canvas, (0, 0), extent);
    let drawn = paint.set_area(area.unwrap_or(whole), whole);
    let functions = &graphics.functions();

    // SAFETY: the pass on the target's framebuffer is active; the set samples
    // an image in GENERAL layout kept alive by the canvas through completion,
    // and the push matches SHADOW's layout.
    unsafe {
        if drawn.is_ok() {
            (functions.bind_pipeline)(command, VK_PIPELINE_BIND_POINT_GRAPHICS, pipeline);
            graphics.bind_sets(command, graphics.layout(), &[set]);
            graphics.push_fragment(command, graphics.layout(), transform);
            (functions.draw)(command, QUAD_VERTEX_COUNT, 1, 0, 0);
        }
        (functions.end_pass)(command);
    }

    // SAFETY: `command` is recording outside a render pass; the target is initialized.
    unsafe { texture.attachment_barrier(command, recording, false) };
    drawn
}
