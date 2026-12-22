use super::constants::{
    VK_ACCESS_SHADER_READ_BIT, VK_ACCESS_TRANSFER_WRITE_BIT, VK_IMAGE_ASPECT_COLOR_BIT,
    VK_IMAGE_LAYOUT_GENERAL, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT,
    VK_IMAGE_USAGE_SAMPLED_BIT, VK_IMAGE_USAGE_TRANSFER_DST_BIT, VK_IMAGE_USAGE_TRANSFER_SRC_BIT,
    VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
    VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_QUEUE_FAMILY_IGNORED,
};
use super::device_image::{DeviceImage, ImageSpec};
use super::ffi::*;
use super::{Category, Format, QuadPipelines};
use std::cell::Cell;
use std::io::{Error, Result};
use std::ptr::null;
use std::rc::Rc;

mod target;
mod window;

use window::Window;

/// Largest surface texture edge accepted, in pixels.
pub const MAX_TEXTURE_EDGE: u32 = 8192;

/// Sampled BGRA8 copy of one client surface, bound to its own descriptor set.
///
/// The image stays in `GENERAL` layout after its initial barrier, so uploads
/// and shader reads only need access barriers.
pub(super) struct Texture {
    storage: DeviceImage,
    /// The canvas recording that last obtained an image or descriptor handle.
    last_recording: Cell<u64>,
    /// Width, height and whether the alpha channel is sampled.
    /// Without alpha the view swizzles alpha to one (XRGB).
    pub dimensions: (u32, u32, bool),
    /// Vulkan format of four-byte texels: BGRA8 or A2R10G10B10.
    pub format: u32,
    pub linear: bool,
    pub pixel_bytes: usize,
    /// Set on partial downscale sources; see `window`.
    window: Option<Window>,
    /// Buffer size a downscale target resamples (`vk::Downscale`).
    downscaled: Cell<Option<(u32, u32)>>,
}

impl Texture {
    pub fn new(
        graphics: Rc<QuadPipelines>,
        width: u32,
        height: u32,
        alpha: bool,
        format: Format,
        linear: bool,
    ) -> Result<Self> {
        Self::create(graphics, (width, height, alpha), format, linear, None)
    }

    /// A texture that `pass`, if any, can draw into.
    fn create(
        graphics: Rc<QuadPipelines>,
        (width, height, alpha): (u32, u32, bool),
        format: Format,
        linear: bool,
        pass: Option<Handle>,
    ) -> Result<Self> {
        if width == 0 || height == 0 || width > MAX_TEXTURE_EDGE || height > MAX_TEXTURE_EDGE {
            return Err(Error::other("invalid surface texture dimensions"));
        }

        let sampled = VK_IMAGE_USAGE_TRANSFER_SRC_BIT
            | VK_IMAGE_USAGE_TRANSFER_DST_BIT
            | VK_IMAGE_USAGE_SAMPLED_BIT;
        let (usage, category) = if pass.is_some() {
            (
                sampled | VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT,
                Category::RenderTargets,
            )
        } else {
            (sampled, Category::ShmUpload)
        };
        let spec = ImageSpec {
            width,
            height,
            format: format.raw(),
            usage,
            opaque: !alpha,
            linear,
            pass,
            category,
        };

        Ok(Self {
            storage: DeviceImage::new(graphics, &spec)?,
            last_recording: Cell::new(0),
            dimensions: (width, height, alpha),
            format: format.raw(),
            linear,
            pixel_bytes: format.planes()[0].bytes as usize,
            window: None,
            downscaled: Cell::new(None),
        })
    }

    /// Framebuffer of a render target (`Texture::target`); null otherwise.
    pub(super) fn framebuffer(&self) -> Handle {
        self.storage.framebuffer
    }

    /// Bytes of device memory behind the image.
    pub(super) fn allocation_bytes(&self) -> usize {
        self.storage.allocation_bytes
    }

    pub(super) fn recorded(&self, recording: u64) -> bool {
        self.last_recording.get() == recording
    }

    /// Image handle for a command recorded by the owning canvas.
    pub(super) fn image(&self, recording: u64) -> Handle {
        self.last_recording.set(recording);
        self.storage.image
    }

    /// Descriptor set for a command recorded by the owning canvas.
    pub(super) fn set(&self, recording: u64) -> Handle {
        self.last_recording.set(recording);
        self.storage.set
    }

    /// Records the barrier moving the fresh image from `UNDEFINED` to
    /// `GENERAL` before its first upload. Later uploads need no per-texture
    /// barrier (see `Canvas::flush_uploads`).
    pub fn initialize(&self, command: Handle, recording: u64) {
        let barrier = ImageMemoryBarrier {
            src_access_mask: 0,
            dst_access_mask: VK_ACCESS_TRANSFER_WRITE_BIT | VK_ACCESS_SHADER_READ_BIT,
            old_layout: VK_IMAGE_LAYOUT_UNDEFINED,
            new_layout: VK_IMAGE_LAYOUT_GENERAL,
            src_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
            dst_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
            image: self.image(recording),
            subresource_range: color_range(),
            ..Default::default()
        };

        // SAFETY: callers record outside a render pass, once, before any other
        // command uses this fresh texture.
        unsafe {
            record_image_barrier_stages(
                &self.storage.graphics,
                command,
                VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT,
                VK_PIPELINE_STAGE_TRANSFER_BIT | VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                &barrier,
            )
        };
    }
}

/// Subresource range of a single-level, single-layer color image.
pub(super) fn color_range() -> ImageSubresourceRange {
    ImageSubresourceRange {
        aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
        level_count: 1,
        layer_count: 1,
        ..Default::default()
    }
}

/// Records one image barrier between all commands before and after it.
///
/// # Safety
///
/// `command` must be a command buffer of `graphics`' device in the recording
/// state, outside a render pass, and `barrier.image` must be in
/// `barrier.old_layout` when the barrier executes.
pub(super) unsafe fn record_image_barrier(
    graphics: &QuadPipelines,
    command: Handle,
    barrier: &ImageMemoryBarrier,
) {
    // SAFETY: upheld by the caller.
    unsafe {
        record_image_barrier_stages(
            graphics,
            command,
            VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
            VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
            barrier,
        )
    };
}

/// Records one image barrier between explicit `src_stage` and `dst_stage` masks.
///
/// # Safety
///
/// `command` must be a command buffer of `graphics`' device in the recording
/// state, outside a render pass, and `barrier.image` must be in
/// `barrier.old_layout` when the barrier executes.
pub(super) unsafe fn record_image_barrier_stages(
    graphics: &QuadPipelines,
    command: Handle,
    src_stage: u32,
    dst_stage: u32,
    barrier: &ImageMemoryBarrier,
) {
    // SAFETY: upheld by the caller; no memory or buffer barriers are passed,
    // so their null arrays have zero length.
    unsafe {
        (graphics.functions.barrier)(
            command,
            src_stage,
            dst_stage,
            0,
            0,
            null(),
            0,
            null(),
            1,
            barrier,
        )
    };
}
