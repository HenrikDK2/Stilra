//! HDR output stage. After the SDR scene pass, COLOR converts the SDR frame and
//! the HDR surfaces drawn in output space into destination-linear light in an
//! RGBA16F image, where translucent layers blend in light; ENCODE then writes
//! the damaged light as ten-bit PQ codes into an A2R10G10B10 image, which
//! frame dumps read. Both images persist, so a frame converts only its damage.
//! A frame whose damage has opaque sources only can skip the light image: COLOR_PQ
//! writes the codes directly (`Paint::light_encoded`), and the light image is
//! allocated on the first frame that needs it.
use super::blur::begin;
use super::canvas::{Area, Canvas, Paint};
use super::constants::{VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_GENERAL};
use super::device_image::{bind_general_view, point_set};
use super::ffi::*;
use super::hdr_pipelines::OutputPipeline;
use super::layers::{EffectImage, Kind, Stage};
use super::pipelines::QUAD_VERTEX_COUNT;

use super::QuadPipelines;
use crate::shaders;
use std::io::{Error, Result};
use std::ptr::{null, null_mut};
use std::rc::Rc;

/// Consecutive direct-encode (`Paint::light_encoded`) frames without `Paint::light()`
/// before releasing the RGBA16F light image (32–64 MiB VRAM at 1440p/4K).
pub(super) const LIGHT_IDLE_FRAMES: u32 = 180;

/// Maximum swapchain target views cached with dedicated descriptor sets.
const MAX_CACHED_VIEWS: usize = 8;

/// One cached descriptor set sampling a specific swapchain target view.
pub(super) struct FrameBinding {
    view: Handle,
    pool: Handle,
    set: Handle,
}

/// Output-sized light and code images plus cached descriptor sets sampling the SDR
/// target views.
pub(super) struct OutputStage {
    pub(super) graphics: Rc<QuadPipelines>,
    /// Allocated by the first frame that blends in light; evicted after idle direct frames.
    pub(super) light: Option<EffectImage>,
    pub(super) codes: Option<EffectImage>,
    /// Unified 10-bpc Gamma 2.2 HDR scene image and lazy SDR capture target.
    pub(super) scene: super::hdr_scene::HdrSceneState,
    /// Cached descriptor sets per scanout target image view (avoids per-frame updates).
    pub(super) frame_sets: Vec<FrameBinding>,
    /// Active descriptor set sampling the current frame's SDR target or scene image.
    pub(super) frame: Handle,
    /// Whether a submitted frame wrote the codes, so passes keep their texels.
    pub(super) written: bool,
    /// Whether a submitted frame wrote the light image.
    pub(super) lit: bool,
    /// Consecutive direct-encode frames recorded while `light` remained allocated.
    pub(super) idle_light_frames: u32,
}

impl OutputStage {
    pub(super) fn submitted(&mut self, direct: bool) {
        self.written = true;
        if !direct {
            self.lit = true;
            self.idle_light_frames = 0;
        } else if self.light.is_some() {
            self.idle_light_frames = self.idle_light_frames.saturating_add(1);
        }
    }

    pub(super) fn image_bytes(&self) -> usize {
        self.light.as_ref().map_or(0, EffectImage::bytes)
            + self.codes.as_ref().map_or(0, EffectImage::bytes)
            + self.scene.image_bytes()
    }

    fn new(canvas: &Canvas, direct: bool) -> Result<Self> {
        let graphics = canvas.graphics.clone();
        let Extent2D { width, height } = canvas.extent;

        // Prepare the light pass and display overlays with the HDR target.
        // The first software pointer or veil can then use it immediately.
        graphics.output_pipeline(color_pipeline(direct))?;
        graphics.output_pipeline(OutputPipeline::Display)?;
        Ok(Self {
            light: None,
            codes: canvas
                .pq_chain
                .is_empty()
                .then(|| EffectImage::new(graphics.clone(), Kind::Pq, width, height))
                .transpose()?,
            scene: Default::default(),
            graphics,
            frame_sets: Vec::new(),
            frame: null_mut(),
            written: false,
            lit: false,
            idle_light_frames: 0,
        })
    }

    /// Returns a descriptor set sampling `view` in `GENERAL` layout, caching one set per
    /// swapchain target view so rotating scanout targets avoid `vkUpdateDescriptorSets`.
    fn select_target_view(&mut self, view: Handle) -> Result<Handle> {
        if let Some(entry) = self.frame_sets.iter().find(|entry| entry.view == view) {
            return Ok(entry.set);
        }

        if self.frame_sets.len() < MAX_CACHED_VIEWS {
            let (mut pool, mut set) = (null_mut(), null_mut());
            let sampler = self.graphics.sampler();
            if let Err(error) =
                // SAFETY: the target view and the pipelines' sampler outlive the pool.
                unsafe {
                    bind_general_view(&self.graphics, view, sampler, &mut pool, &mut set)
                }
            {
                if !pool.is_null() {
                    // SAFETY: `pool` was created for this device and failed before use.
                    unsafe {
                        (self.graphics.functions().destroy_descriptors)(
                            self.graphics.device().device(),
                            pool,
                            null(),
                        )
                    };
                }
                return Err(error);
            }
            self.frame_sets.push(FrameBinding { view, pool, set });
            return Ok(set);
        }

        let entry = &mut self.frame_sets[0];
        // SAFETY: `uploads` waited for the previous frame, the last user of the set.
        unsafe { point_set(&self.graphics, entry.set, view, self.graphics.sampler()) };
        entry.view = view;
        Ok(entry.set)
    }

    /// Drops any cached descriptor set pointing at destroyed target `view`.
    pub(super) fn forget_view(&mut self, view: Handle) {
        let mut index = 0;
        while index < self.frame_sets.len() {
            if self.frame_sets[index].view == view {
                let removed = self.frame_sets.swap_remove(index);
                if self.frame == removed.set {
                    self.frame = null_mut();
                }
                // SAFETY: caller drops the view only once no command references it.
                unsafe {
                    (self.graphics.functions().destroy_descriptors)(
                        self.graphics.device().device(),
                        removed.pool,
                        null(),
                    )
                };
            } else {
                index += 1;
            }
        }
    }

    /// Drops `light` after `LIGHT_IDLE_FRAMES` consecutive direct-encode frames.
    /// Call only once the previous submission is confirmed complete.
    pub(super) fn evict_idle_light(&mut self) -> bool {
        if self.light.is_some() && self.idle_light_frames >= LIGHT_IDLE_FRAMES {
            self.light = None;
            self.lit = false;
            self.idle_light_frames = 0;
            return true;
        }
        false
    }

    /// The set sampling the canvas target (in `GENERAL` while sampled).
    pub(super) fn frame_set(&self) -> Handle {
        self.frame
    }

    /// The set sampling the light image, once a frame allocated it.
    pub(super) fn light_set(&self) -> Option<Handle> {
        self.light.as_ref().map(|light| light.storage.set())
    }

    pub(super) fn light_image(&self) -> Option<&EffectImage> {
        self.light.as_ref()
    }
}

impl Canvas {
    /// Evicts an idle HDR RGBA16F light image once no GPU submission can reference it.
    pub(super) fn evict_idle_hdr(&mut self) {
        if let Some(hdr) = &mut self.hdr {
            hdr.evict_idle_light();
        }
    }
}

/// Barrier before a pass into an image: discard until a frame wrote it once.
pub(super) fn before(written: bool) -> Stage {
    if written {
        Stage::Preserve
    } else {
        Stage::Discard
    }
}

fn color_pipeline(direct: bool) -> OutputPipeline {
    if direct {
        OutputPipeline::ColorPq
    } else {
        OutputPipeline::Color
    }
}

impl Drop for OutputStage {
    fn drop(&mut self) {
        // SAFETY: the canvas drains its command slot before the stage drops;
        // freeing each pool frees its set.
        unsafe {
            for entry in &self.frame_sets {
                (self.graphics.functions().destroy_descriptors)(
                    self.graphics.device().device(),
                    entry.pool,
                    null(),
                );
            }
        }
    }
}

/// Recording into the light image of the HDR output stage. Convert the SDR
/// frame under every damaged rect first, then draw HDR surfaces bottom to top.
pub struct Light<'a> {
    pub(super) paint: Paint<'a>,
    /// The code framebuffer COLOR_PQ draws into, when the light image is skipped.
    pub(super) direct: Option<Handle>,
}

impl<'a> Paint<'a> {
    /// Ends the SDR scene pass and begins the light pass.
    pub fn light(self) -> Result<Light<'a>> {
        self.begin_light(false)
    }

    /// Like `light`, but every draw writes PQ codes directly, skipping the light
    /// image: sources must be opaque, `submit` takes no ICC cube and no `shown`
    /// sprite over codes.
    pub fn light_encoded(self) -> Result<Light<'a>> {
        self.begin_light(true)
    }

    fn begin_light(self, direct: bool) -> Result<Light<'a>> {
        self.canvas.ensure_sdr_pass("light")?;

        let canvas = self.canvas;
        let command = canvas.slot.command();

        if canvas.scene_pass {
            canvas.end_scene();
        } else {
            // SAFETY: the canvas pass began exactly one inline subpass.
            unsafe { (canvas.graphics.functions().end_pass)(command) };
            canvas.slot.gpu_boundary("gpu-hdr-scene");
        }

        if canvas.hdr.is_none() {
            canvas.hdr = Some(OutputStage::new(canvas, direct)?);
        }

        let scene_set = canvas
            .sdr
            .as_ref()
            .filter(|_| canvas.scene_pass)
            .map(|scene| scene.storage.set());
        let target_view = canvas.target.as_ref().map(|target| target.view);
        let stage = canvas.hdr.as_mut().expect("created above");
        stage.frame = match scene_set {
            Some(set) => set,
            None => stage.select_target_view(target_view.expect("SDR pass allocated target"))?,
        };

        // The scene image stays in GENERAL; the target was not drawn this frame.
        if !canvas.scene_pass {
            canvas.transition(
                VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                VK_IMAGE_LAYOUT_GENERAL,
            );
        }

        let extent = canvas.extent;
        let direct = if direct {
            Some(canvas.begin_codes(None))
        } else {
            let graphics = canvas.graphics.clone();
            let stage = canvas.hdr.as_mut().expect("created above");
            if stage.light.is_none() {
                let light =
                    EffectImage::new(graphics.clone(), Kind::Float, extent.width, extent.height)?;
                stage.light = Some(light);
            }
            let light = stage.light.as_ref().expect("created above");
            light.barrier(command, before(stage.lit));
            let framebuffer = light.storage.framebuffer();
            let render_area = Rect2D {
                offset: Offset2D::default(),
                extent,
            };
            begin(canvas, graphics.float_pass(), framebuffer, render_area);
            None
        };

        let origin = canvas.origin;

        Ok(Light {
            paint: Paint::new(canvas, origin, extent),
            direct,
        })
    }
}

impl Light<'_> {
    /// Replaces the light inside `clip` with the SDR frame converted by `transform`.
    pub fn frame(&mut self, clip: Area, transform: &shaders::Color) -> Result<()> {
        let output = self.paint.canvas.visible();
        let set = self
            .paint
            .canvas
            .hdr
            .as_ref()
            .expect("a light pass has a stage")
            .frame;

        self.draw(set, output, clip, transform)
    }

    /// Draws texture `id`, or the dma-buf this frame samples as `id`
    /// (`Uploads::dmabuf`), stretched over `viewport`, clipped to `clip`,
    /// converted by `transform` and blended over the light by its coverage.
    pub fn texture(
        &mut self,
        id: u32,
        viewport: Area,
        clip: Area,
        transform: &shaders::Color,
    ) -> Result<()> {
        let canvas = &self.paint.canvas;
        let set = match canvas.dmabufs.binding(id) {
            Some(binding) => binding.set,
            None => canvas
                .textures
                .get(&id)
                .map(|texture| texture.set(canvas.recording))
                .ok_or_else(|| Error::other("unknown texture"))?,
        };

        self.draw(set, viewport, clip, transform)
    }

    fn draw(
        &mut self,
        set: Handle,
        viewport: Area,
        clip: Area,
        transform: &shaders::Color,
    ) -> Result<()> {
        self.paint.set_area(viewport, clip)?;

        // COLOR_PQ writes codes without blending, so only opaque sources may use it.
        if self.direct.is_some() && transform.src_tf & shaders::OPAQUE == 0 {
            return Err(Error::other("encoded light draws need opaque sources"));
        }

        let (pipeline, layout) = {
            let graphics = &self.paint.canvas.graphics;
            let pipeline = graphics.output_pipeline(color_pipeline(self.direct.is_some()))?;
            (pipeline, graphics.layout())
        };

        // SAFETY: the light pass is active; the set samples an image in GENERAL
        // layout that lives through completion, and the push matches COLOR.
        unsafe {
            self.paint.bind_pipeline(pipeline);
            self.paint.bind_set(layout, set);
            let graphics = &self.paint.canvas.graphics;
            let command = self.paint.canvas.slot.command();
            let transform = super::shadow::seen_from(*transform, self.paint.canvas.origin);
            graphics.push_fragment(command, layout, &transform);
            (graphics.functions().draw)(command, QUAD_VERTEX_COUNT, 1, 0, 0);
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests;
