//! Drawing operations inside an active unified 10-bpc Gamma 2.2 HDR render pass:
//! `fill_sdr`, `fill_hdr`, `color_quad`, and `textured_hdr` (`BLIT_HDR` / `ROUNDED_HDR`).
mod quad;
use super::canvas::{Area, Paint};
use super::dmabuf_frame::Binding;
use super::ffi::Handle;
use super::hdr_scene_pipelines::{HdrScenePipeline, YcbcrHdrKind};
use super::layers::Kind;
use super::pipelines::{QUAD_VERTEX_COUNT, VK_SHADER_STAGE_FRAGMENT_BIT};
use super::quad::Texture;
use super::{HdrSceneParams, color_quad_opacity, hdr_blit_flags};
use crate::prelude::*;
use crate::shaders;
pub use quad::{ColorQuad, ResolvedHdrQuad};
use std::io::{Error, Result};
use std::ptr::from_ref;

/// `Paint` methods of this module.
pub trait PaintHdrDraw {
    /// Fills `area` with premultiplied SDR Gamma 2.2 `rgba`, converting into Gamma 2.2 `H`
    /// automatically when painting in `HdrScene` mode.
    fn fill_sdr(&mut self, area: Area, rgba: [f32; 4]) -> Result<()>;

    fn fill_hdr(&mut self, area: Area, rgba: [f32; 4]) -> Result<()>;

    /// Draws any color-managed or HDR surface (PQ, HLG, scRGB, P3, sRGB, 10-bit, Y'CbCr)
    /// directly into the active unified 10-bpc Gamma 2.2 HDR pass.
    fn color_quad(&mut self, id: u32, quad: ColorQuad<'_>) -> Result<()>;

    fn textured_hdr(
        &mut self,
        texture: Texture<'_>,
        viewport: Area,
        scissor: Area,
        style: Option<shaders::Rounded>,
        opacity: f32,
    ) -> Result<()>;

    fn resolve_hdr_quad(
        &mut self,
        texture: Texture<'_>,
        rounded: bool,
        opacity: f32,
    ) -> Result<ResolvedHdrQuad>;

    fn record_hdr_quad(
        &mut self,
        params: HdrSceneParams,
        quad: &ResolvedHdrQuad,
        style: Option<shaders::Rounded>,
        opacity: f32,
    );
}

impl PaintHdrDraw for Paint<'_> {
    #[inline]
    fn fill_sdr(&mut self, area: Area, rgba: [f32; 4]) -> Result<()> {
        let color = match self.hdr_scene {
            Some(params) => params.sdr_rgba_to_hdr(rgba),
            None => rgba,
        };
        self.fill(area, color)
    }

    fn fill_hdr(&mut self, area: Area, rgba: [f32; 4]) -> Result<()> {
        self.set_area(area, area)?;
        let kind = if rgba[3] == 1.0 {
            HdrScenePipeline::FillOpaque
        } else {
            HdrScenePipeline::Fill
        };

        let pipeline = self.canvas.graphics.hdr_scene_pipeline(kind)?;

        // SAFETY: `hdr_scene_pass` is active and `rgba` matches `FILL`'s vec4 push constant.
        unsafe {
            self.bind_pipeline(pipeline);
            let graphics = &self.canvas.graphics;
            let command = self.canvas.slot.command();
            (graphics.functions().push)(
                command,
                graphics.layout(),
                VK_SHADER_STAGE_FRAGMENT_BIT,
                0,
                size_of::<[f32; 4]>() as u32,
                rgba.as_ptr().cast(),
            );
            (graphics.functions().draw)(command, QUAD_VERTEX_COUNT, 1, 0, 0);
        }

        Ok(())
    }

    fn color_quad(&mut self, id: u32, quad: ColorQuad<'_>) -> Result<()> {
        let Some(params) = self.hdr_scene else {
            return Err(Error::other("color_quad requires an HDR scene pass"));
        };

        self.set_area(quad.viewport, quad.clip)?;

        let canvas = &self.canvas;
        let (set, ycbcr) = match canvas.dmabufs.binding(id) {
            Some(binding) => (binding.set(), binding.ycbcr),
            None => {
                let texture = canvas
                    .textures
                    .get(&id)
                    .ok_or_else(|| Error::other("unknown texture"))?;
                (texture.set(canvas.recording), None)
            }
        };

        let mut push = super::shadow::seen_from(*quad.color, self.origin);
        // Use PQ transfer code so color.glsl gamut-clips against peak_comp (p.dst.y)
        // rather than min(p.dst.x, p.dst.y).
        push.dst[1] = params.peak_comp;
        push.dst[2] = color_quad_opacity(quad.opacity)?;
        push.dst_tf = 1;
        if quad.opaque {
            push.src_tf |= shaders::OPAQUE;
        }

        let is_opaque = (push.src_tf & shaders::OPAQUE) != 0 && push.dst[2] >= 1.0;
        if push.dst[2] >= 1.0 {
            push.src_tf |= shaders::HDR_COLOR_DITHER;
        }

        let graphics = &self.canvas.graphics;
        let (pipeline, layout) = match ycbcr {
            Some(ycbcr) if ycbcr.bottom().is_some() => {
                return Err(Error::other(
                    "bottom-sited Y'CbCr unsupported in HDR color_quad",
                ));
            }
            Some(ycbcr) => {
                let kind = if is_opaque {
                    YcbcrHdrKind::ColorOpaque
                } else {
                    YcbcrHdrKind::Color
                };
                (graphics.ycbcr_hdr_pipeline(ycbcr, kind)?, ycbcr.layout())
            }
            None => {
                let kind = if is_opaque {
                    HdrScenePipeline::ColorOpaque
                } else {
                    HdrScenePipeline::Color
                };
                (graphics.hdr_scene_pipeline(kind)?, graphics.layout())
            }
        };

        // SAFETY: `hdr_scene_pass` is active, `set` samples a live texture/dmabuf in
        // `GENERAL` layout, and `push` is 128 bytes matching `COLOR_HDR`.
        unsafe {
            self.bind_pipeline(pipeline);
            self.bind_set(layout, set);
            let graphics = &self.canvas.graphics;
            let command = self.canvas.slot.command();
            graphics.push_fragment(command, layout, &push);
            (graphics.functions().draw)(command, QUAD_VERTEX_COUNT, 1, 0, 0);
        }

        Ok(())
    }

    #[inline]
    fn textured_hdr(
        &mut self,
        texture: Texture<'_>,
        viewport: Area,
        scissor: Area,
        style: Option<shaders::Rounded>,
        opacity: f32,
    ) -> Result<()> {
        let params = self.hdr_scene.expect("checked by caller");
        self.set_area(viewport, scissor)?;
        let quad = self.resolve_hdr_quad(texture, style.is_some(), opacity)?;
        self.record_hdr_quad(params, &quad, style, opacity);
        Ok(())
    }

    fn resolve_hdr_quad(
        &mut self,
        texture: Texture<'_>,
        rounded: bool,
        opacity: f32,
    ) -> Result<ResolvedHdrQuad> {
        // SAFETY: callers pass sets of textures and images this canvas holds.
        let rgba = |set| unsafe { Binding::plain(set) };
        let canvas = &mut self.canvas;
        let mut opaque_texels = false;
        let mut passthrough = false;
        let edge_image = match texture {
            Texture::Edge(_, edge) => edge,
            _ => [0.0; 4],
        };

        let (id, binding) = match texture {
            Texture::Surface(id) | Texture::Edge(id, _) => {
                let binding = match canvas.dmabufs.binding(id) {
                    Some(binding) => binding,
                    None => {
                        let tex = canvas
                            .textures
                            .get(&id)
                            .ok_or_else(|| Error::other("unknown texture"))?;
                        opaque_texels = !tex.has_alpha();
                        rgba(tex.set(canvas.recording))
                    }
                };
                (id, binding)
            }
            Texture::Layer(layer) => {
                let image = canvas.effects.get(layer.image());
                passthrough = image.kind == Kind::HdrLayer;
                let mut binding = rgba(image.storage.set());
                if image.width != layer.area().width || image.height != layer.area().height {
                    binding.crop = [0, 0, layer.area().width as i32, layer.area().height as i32];
                }
                (0, binding)
            }
        };

        let has_ycbcr = binding.ycbcr.is_some();
        if has_ycbcr {
            canvas.slot.gpu_surface_boundary("gpu-scene-surface", id);
        }

        let opaque = opaque_texels && opacity >= 1.0 && !rounded;
        let graphics = &canvas.graphics;
        let (pipeline, layout) = match binding.ycbcr {
            Some(ycbcr) if ycbcr.bottom().is_some() => {
                return Err(Error::other("bottom-sited Y'CbCr unsupported in HDR scene"));
            }
            Some(ycbcr) => {
                let kind = if rounded {
                    YcbcrHdrKind::Rounded
                } else {
                    YcbcrHdrKind::Blit
                };
                (graphics.ycbcr_hdr_pipeline(ycbcr, kind)?, ycbcr.layout())
            }
            None => {
                let kind = if rounded {
                    HdrScenePipeline::Rounded
                } else if opaque {
                    HdrScenePipeline::BlitOpaque
                } else {
                    HdrScenePipeline::Blit
                };
                (graphics.hdr_scene_pipeline(kind)?, graphics.layout())
            }
        };

        let flags = hdr_blit_flags(passthrough, opacity);

        Ok(ResolvedHdrQuad {
            id,
            set: binding.set(),
            has_ycbcr,
            signal_gain: binding.signal_gain,
            crop: binding.crop,
            edge_image,
            pipeline,
            layout,
            flags,
        })
    }

    fn record_hdr_quad(
        &mut self,
        params: HdrSceneParams,
        quad: &ResolvedHdrQuad,
        style: Option<shaders::Rounded>,
        opacity: f32,
    ) {
        let rounded = style.map(|s| shaders::RoundedHdr {
            sdr_to_hdr: params.sdr_to_hdr,
            border: s.border,
            size: s.size,
            radius: s.radius,
            width: s.width,
            opacity: s.opacity,
            signal_gain: quad.signal_gain,
            crop: quad.crop,
            flags: quad.flags,
        });
        let blit = shaders::BlitHdr {
            sdr_to_hdr: params.sdr_to_hdr,
            opacity,
            signal_gain: quad.signal_gain,
            crop: quad.crop,
            edge_image: quad.edge_image,
            flags: quad.flags,
        };
        let (len, ptr) = match &rounded {
            Some(r) => (size_of_val(r), from_ref(r).cast()),
            None => (size_of_val(&blit), from_ref(&blit).cast()),
        };

        // SAFETY: `hdr_scene_pass` is active, set/layout/pipeline match, push fits <= 128 B.
        unsafe {
            self.bind_pipeline(quad.pipeline);
            self.bind_set(quad.layout, quad.set);
            let graphics = &self.canvas.graphics;
            let command = self.canvas.slot.command();
            (graphics.functions().push)(
                command,
                quad.layout,
                VK_SHADER_STAGE_FRAGMENT_BIT,
                0,
                len as u32,
                ptr,
            );
            (graphics.functions().draw)(command, QUAD_VERTEX_COUNT, 1, 0, 0);
        }

        if quad.has_ycbcr {
            self.canvas
                .slot
                .gpu_surface_boundary("gpu-dmabuf-color", quad.id);
        }
    }
}
