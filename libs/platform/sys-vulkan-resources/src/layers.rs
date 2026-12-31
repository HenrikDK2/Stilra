//! Offscreen images for effects: backdrop layers and blur intermediates.
//!
//! Images stay in `GENERAL` layout, so one descriptor set samples them after
//! any render pass that wrote them. effect_pool.rs hands each request its
//! own image while its output is in use, then keeps images across frames.
use super::constants::{
    VK_ACCESS_COLOR_ATTACHMENT_READ_BIT, VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
    VK_ACCESS_SHADER_READ_BIT, VK_FORMAT_A2B10G10R10_UNORM_PACK32,
    VK_FORMAT_A2R10G10B10_UNORM_PACK32, VK_FORMAT_B8G8R8A8_UNORM, VK_IMAGE_LAYOUT_GENERAL,
    VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT, VK_IMAGE_USAGE_SAMPLED_BIT,
    VK_IMAGE_USAGE_TRANSFER_SRC_BIT, VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
    VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT, VK_QUEUE_FAMILY_IGNORED,
};
use super::device_image::{DeviceImage, ImageSpec};
use super::ffi::*;
use super::pipelines::VK_FORMAT_R16G16B16A16_SFLOAT;
use stilra_sys_vulkan_api::vk::Area;

use super::texture::{color_range, record_image_barrier_stages};

use super::{Category, QuadPipelines};
use std::io::Result;
use std::rc::Rc;

// `VkImageUsageFlagBits` used by effect images.

/// Barrier points around a render pass into an effect image.
#[derive(Clone, Copy)]
pub enum Stage {
    /// Before a pass that overwrites what is read later: drop old contents.
    Discard,
    /// Before a pass into part of an image whose other texels stay valid.
    Preserve,
    /// After a pass: make the color writes visible to fragment shader reads.
    Written,
}

/// Pixel formats of effect images.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// BGRA8 backdrop layers, drawn with the quad pipelines.
    Layer,
    /// Persistent untuned BGRA8 scene, also readable by capture transfers.
    Sdr,
    /// RGBA16F blur intermediates.
    Float,
    /// Ten-bit PQ output codes, readable by transfers for frame dumps.
    Pq,
    /// Persistent unified 10-bpc Gamma 2.2 HDR scene (`A2B10G10R10_UNORM`).
    HdrScene,
    /// Pooled 10-bpc Gamma 2.2 HDR backdrop layers (`A2B10G10R10_UNORM`).
    HdrLayer,
}

impl Kind {
    fn format(self) -> u32 {
        match self {
            Self::Layer | Self::Sdr => VK_FORMAT_B8G8R8A8_UNORM,
            Self::Float => VK_FORMAT_R16G16B16A16_SFLOAT,
            Self::Pq => VK_FORMAT_A2R10G10B10_UNORM_PACK32,
            Self::HdrScene | Self::HdrLayer => VK_FORMAT_A2B10G10R10_UNORM_PACK32,
        }
    }

    fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Layer | Self::Sdr | Self::Pq | Self::HdrScene | Self::HdrLayer => 4,
            Self::Float => 8,
        }
    }

    fn usage(self) -> u32 {
        let drawn = VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT;

        match self {
            Self::Float => drawn,
            // Layers patch capture readbacks (capture_patch.rs).
            Self::Layer | Self::Pq | Self::Sdr | Self::HdrScene | Self::HdrLayer => {
                drawn | VK_IMAGE_USAGE_TRANSFER_SRC_BIT
            }
        }
    }

    #[inline]
    pub fn pass(self, graphics: &QuadPipelines) -> Result<Handle> {
        match self {
            Self::Layer | Self::Sdr => Ok(graphics.layer_pass()),
            Self::Float => Ok(graphics.float_pass()),
            Self::Pq => Ok(graphics.hdr().pass()),
            Self::HdrScene | Self::HdrLayer => graphics.hdr_scene_pass(),
        }
    }
}

/// What a held image shows: it is handed back only for the same.
#[derive(Clone, Copy)]
pub enum Shown {
    /// A finished layer over this output area.
    Layer(Area),
    /// Blurred grid cells: the first cell and how many.
    Blur { first: [i32; 2], size: [i32; 2] },
}

impl PartialEq for Shown {
    fn eq(&self, other: &Self) -> bool {
        let area = |area: &Area| (area.x, area.y, area.width, area.height);

        match (self, other) {
            (Self::Layer(one), Self::Layer(two)) => area(one) == area(two),
            (
                Self::Blur { first, size },
                Self::Blur {
                    first: from,
                    size: cells,
                },
            ) => first == from && size == cells,
            _ => false,
        }
    }
}

/// One sampled color attachment.
pub struct EffectImage {
    pub storage: DeviceImage,
    pub kind: Kind,
    pub width: u32,
    pub height: u32,
    /// Frame number of the last request served by this image.
    pub used: u64,
    /// Which `EffectImages::acquire` owns it; tokens carry the number.
    pub generation: u64,
    /// A submitted pass populated the persistent SDR scene.
    pub initialized: bool,
    /// Its last reader was recorded, so another pass may overwrite this image.
    pub reusable: bool,
    /// Kept for a later frame under this id (`EffectImages::hold`).
    pub held: Option<(u32, Shown)>,
}

impl EffectImage {
    pub fn new(graphics: Rc<QuadPipelines>, kind: Kind, width: u32, height: u32) -> Result<Self> {
        let spec = ImageSpec {
            width,
            height,
            format: kind.format(),
            usage: kind.usage(),
            opaque: false,
            linear: false,
            pass: Some(kind.pass(&graphics)?),
            category: Category::RenderTargets,
        };

        // SAFETY: a supported format and usage with the matching pass of this device.
        let storage = unsafe { DeviceImage::new(graphics, &spec) }?;

        Ok(Self {
            storage,
            kind,
            width,
            height,
            used: 0,
            generation: 0,
            initialized: false,
            reusable: false,
            held: None,
        })
    }

    /// Records the barrier for `stage` of a render pass into this image.
    /// # Safety
    /// `command` is a recording buffer of this image's device, outside a render pass.
    pub unsafe fn barrier(&self, command: Handle, stage: Stage) {
        let written = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
        let color_out = VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT;
        let frag = VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT;

        let (src_stage, dst_stage, src_access_mask, dst_access_mask, old_layout) = match stage {
            Stage::Discard => (frag, color_out, 0, written, VK_IMAGE_LAYOUT_UNDEFINED),
            Stage::Preserve => (
                color_out | frag,
                color_out,
                written | VK_ACCESS_SHADER_READ_BIT,
                written | VK_ACCESS_COLOR_ATTACHMENT_READ_BIT,
                VK_IMAGE_LAYOUT_GENERAL,
            ),
            Stage::Written => (
                color_out,
                frag,
                written,
                VK_ACCESS_SHADER_READ_BIT,
                VK_IMAGE_LAYOUT_GENERAL,
            ),
        };

        let barrier = ImageMemoryBarrier {
            src_access_mask,
            dst_access_mask,
            old_layout,
            new_layout: VK_IMAGE_LAYOUT_GENERAL,
            src_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
            dst_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
            image: self.storage.image(),
            subresource_range: color_range(),
            ..Default::default()
        };

        // SAFETY: callers record outside a render pass. Discard is used only
        // where the pass overwrites everything later read; preserving and
        // written images are in GENERAL after their first pass.
        unsafe {
            record_image_barrier_stages(
                self.storage.graphics(),
                command,
                src_stage,
                dst_stage,
                &barrier,
            );
        }
    }

    #[inline]
    pub fn bytes(&self) -> usize {
        self.width as usize * self.height as usize * self.kind.bytes_per_pixel()
    }
}
