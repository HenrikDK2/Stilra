use super::constants::{
    VK_ACCESS_SHADER_READ_BIT, VK_ACCESS_TRANSFER_WRITE_BIT, VK_IMAGE_LAYOUT_GENERAL,
    VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT, VK_IMAGE_USAGE_SAMPLED_BIT,
    VK_IMAGE_USAGE_TRANSFER_DST_BIT, VK_IMAGE_USAGE_TRANSFER_SRC_BIT,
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
pub use stilra_sys_vulkan_ffi::ffi::color_range;

mod commit;
pub(crate) use commit::BYTES_PER_PIXEL;
mod target;
mod window;

use window::Window;

/// What a new texture holds.
struct Shape {
    width: u32,
    height: u32,
    alpha: bool,
}

pub use stilra_sys_vulkan_api::vk::MAX_TEXTURE_EDGE;

/// Sampled BGRA8 copy of one client surface, bound to its own descriptor set.
///
/// The image stays in `GENERAL` layout after its initial barrier, so uploads
/// and shader reads only need access barriers.
pub struct Texture {
    storage: DeviceImage,
    /// The canvas recording that last obtained an image or descriptor handle.
    last_recording: Cell<u64>,
    /// Width and height in texels.
    pub(crate) size: [u32; 2],
    /// The alpha channel is sampled; without it the view swizzles alpha to one (XRGB).
    alpha: bool,
    /// Vulkan format of four-byte texels: BGRA8 or A2R10G10B10.
    pub(crate) format: u32,
    pub(crate) linear: bool,
    pub(crate) pixel_bytes: usize,
    /// Set on partial downscale sources; see `window`.
    window: Option<Window>,
    /// Buffer size a downscale target resamples (`vk::Downscale`).
    downscaled: Cell<Option<(u32, u32)>>,
}

impl Texture {
    /// Width and height in texels.
    #[inline]
    pub fn size(&self) -> [u32; 2] {
        self.size
    }

    /// Whether the alpha channel is sampled.
    #[inline]
    pub fn has_alpha(&self) -> bool {
        self.alpha
    }

    /// Vulkan format of the texels.
    #[inline]
    pub fn format(&self) -> u32 {
        self.format
    }

    #[inline]
    pub fn linear(&self) -> bool {
        self.linear
    }

    #[inline]
    pub fn pixel_bytes(&self) -> usize {
        self.pixel_bytes
    }

    pub fn new(
        graphics: Rc<QuadPipelines>,
        width: u32,
        height: u32,
        alpha: bool,
        format: Format,
        linear: bool,
    ) -> Result<Self> {
        let shape = Shape {
            width,
            height,
            alpha,
        };
        Self::create(graphics, shape, format, linear, None)
    }

    /// A texture that `pass`, if any, can draw into.
    fn create(
        graphics: Rc<QuadPipelines>,
        shape: Shape,
        format: Format,
        linear: bool,
        pass: Option<Handle>,
    ) -> Result<Self> {
        let Shape {
            width,
            height,
            alpha,
        } = shape;

        if width == 0 || height == 0 || width > MAX_TEXTURE_EDGE || height > MAX_TEXTURE_EDGE {
            return Err(Error::other("invalid surface texture dimensions"));
        }

        // Y'CbCr images need a sampler conversion that this view does not have.
        if format.is_ycbcr() {
            return Err(Error::other("invalid surface texture format"));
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
            // SAFETY: a `Format`, matching usage, a checked size and our own pass.
            storage: unsafe { DeviceImage::new(graphics, &spec) }?,
            last_recording: Cell::new(0),
            size: [width, height],
            alpha,
            format: format.raw(),
            linear,
            pixel_bytes: format.planes()[0].bytes as usize,
            window: None,
            downscaled: Cell::new(None),
        })
    }

    /// Framebuffer of a render target (`Texture::target`); null otherwise.
    pub fn framebuffer(&self) -> Handle {
        self.storage.framebuffer
    }

    /// Bytes of device memory behind the image.
    pub fn allocation_bytes(&self) -> usize {
        self.storage.allocation_bytes
    }

    pub fn recorded(&self, recording: u64) -> bool {
        self.last_recording.get() == recording
    }

    /// Image handle for a command recorded by the owning canvas.
    #[inline]
    pub fn image(&self, recording: u64) -> Handle {
        self.last_recording.set(recording);
        self.storage.image
    }

    /// Descriptor set for a command recorded by the owning canvas.
    #[inline]
    pub fn set(&self, recording: u64) -> Handle {
        self.last_recording.set(recording);
        self.storage.set
    }

    /// Records the barrier moving the fresh image from `UNDEFINED` to
    /// `GENERAL` before its first upload. Later uploads need no per-texture
    /// barrier (see `Canvas::flush_uploads`).
    ///
    /// # Safety
    ///
    /// `command` must be recording on this texture's device, outside a render pass.
    pub unsafe fn initialize(&self, command: Handle, recording: u64) {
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

/// Records one image barrier between all commands before and after it.
///
/// # Safety
///
/// `command` must be a command buffer of `graphics`' device in the recording
/// state, outside a render pass, and `barrier.image` must be in
/// `barrier.old_layout` when the barrier executes.
pub unsafe fn record_image_barrier(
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
pub unsafe fn record_image_barrier_stages(
    graphics: &QuadPipelines,
    command: Handle,
    src_stage: u32,
    dst_stage: u32,
    barrier: &ImageMemoryBarrier,
) {
    // SAFETY: upheld by the caller; no memory or buffer barriers are passed,
    // so their null arrays have zero length.
    unsafe {
        (graphics.functions().barrier)(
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
