use super::ffi::*;
use super::layers::{EffectImage, Kind, Stage};
use super::{Canvas, QuadPipelines};
use std::io::Result;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use stilra_sys_vulkan_memory::device_image::{bind_general_view, point_set};
use stilra_sys_vulkan_pipelines::hdr_pipelines::OutputPipeline;

/// Consecutive direct-encode (`Paint::light_encoded`) frames without `Paint::light()`
/// before releasing the RGBA16F light image (32–64 MiB VRAM at 1440p/4K).
pub const LIGHT_IDLE_FRAMES: u32 = 180;

/// Maximum swapchain target views cached with dedicated descriptor sets.
pub const MAX_CACHED_VIEWS: usize = 8;

/// One cached descriptor set sampling a specific swapchain target view.
pub struct FrameBinding {
    pub(crate) view: Handle,
    pub(crate) pool: Handle,
    pub(crate) set: Handle,
}

/// Output-sized light and code images plus cached descriptor sets sampling the SDR
/// target views.
pub struct OutputStage {
    pub graphics: Rc<QuadPipelines>,
    /// Allocated by the first frame that blends in light; evicted after idle direct frames.
    pub light: Option<EffectImage>,
    pub codes: Option<EffectImage>,
    /// Unified 10-bpc Gamma 2.2 HDR scene image and lazy SDR capture target.
    pub scene: super::hdr_state::HdrSceneState,
    /// Cached descriptor sets per scanout target image view (avoids per-frame updates).
    pub frame_sets: Vec<FrameBinding>,
    /// Active descriptor set sampling the current frame's SDR target or scene image.
    pub frame: Handle,
    /// Whether a submitted frame wrote the codes, so passes keep their texels.
    pub written: bool,
    /// Whether a submitted frame wrote the light image.
    pub lit: bool,
    /// Consecutive direct-encode frames recorded while `light` remained allocated.
    pub idle_light_frames: u32,
}

impl OutputStage {
    pub fn submitted(&mut self, direct: bool) {
        self.written = true;
        if !direct {
            self.lit = true;
            self.idle_light_frames = 0;
        } else if self.light.is_some() {
            self.idle_light_frames = self.idle_light_frames.saturating_add(1);
        }
    }

    #[inline]
    pub fn image_bytes(&self) -> usize {
        self.light.as_ref().map_or(0, EffectImage::bytes)
            + self.codes.as_ref().map_or(0, EffectImage::bytes)
            + self.scene.image_bytes()
    }

    pub fn new(canvas: &Canvas, direct: bool) -> Result<Self> {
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
    /// # Safety
    /// `view` is a live image view of this stage's device. Call `forget_view` before
    /// destroying it, once no recorded command still uses the returned set.
    pub unsafe fn select_target_view(&mut self, view: Handle) -> Result<Handle> {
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
    pub fn forget_view(&mut self, view: Handle) {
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
    pub fn evict_idle_light(&mut self) -> bool {
        if self.light.is_some() && self.idle_light_frames >= LIGHT_IDLE_FRAMES {
            self.light = None;
            self.lit = false;
            self.idle_light_frames = 0;
            return true;
        }
        false
    }

    /// The set sampling the canvas target (in `GENERAL` while sampled).
    #[inline]
    pub fn frame_set(&self) -> Handle {
        self.frame
    }

    /// The set sampling the light image, once a frame allocated it.
    #[inline]
    pub fn light_set(&self) -> Option<Handle> {
        self.light.as_ref().map(|light| light.storage.set())
    }

    #[inline]
    pub fn light_image(&self) -> Option<&EffectImage> {
        self.light.as_ref()
    }
}

impl Canvas {
    /// Evicts an idle HDR RGBA16F light image once no GPU submission can reference it.
    #[inline]
    pub fn evict_idle_hdr(&mut self) {
        if let Some(hdr) = &mut self.hdr {
            hdr.evict_idle_light();
        }
    }
}

/// Barrier before a pass into an image: discard until a frame wrote it once.
#[inline]
pub fn before(written: bool) -> Stage {
    if written {
        Stage::Preserve
    } else {
        Stage::Discard
    }
}

#[inline]
pub fn color_pipeline(direct: bool) -> OutputPipeline {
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

impl OutputStage {
    /// Creates an output stage for the unified HDR scene pass without eagerly
    /// compiling legacy `COLOR` or `DISPLAY` pipelines.
    pub fn new_scene(canvas: &Canvas) -> Result<Self> {
        let graphics = canvas.graphics.clone();
        let Extent2D { width, height } = canvas.extent;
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
}
