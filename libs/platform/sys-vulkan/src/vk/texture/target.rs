//! Surface textures the GPU draws instead of uploading: the SDR shadow of a
//! sampled HDR dma-buf (`Uploads::convert`).
use super::super::ffi::*;
use super::super::{Format, QuadPipelines, check};
use super::{
    Texture, VK_ACCESS_SHADER_READ_BIT, VK_ACCESS_TRANSFER_WRITE_BIT, VK_IMAGE_LAYOUT_GENERAL,
    VK_QUEUE_FAMILY_IGNORED, color_range, record_image_barrier,
};
use std::io::Result;
use std::ptr::null;
use std::rc::Rc;

/// `VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT` from vulkan_core.h.
const VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT: u32 = 0x100;

impl Texture {
    /// A premultiplied BGRA8 texture that is also a `layer_pass` color attachment.
    pub(in super::super) fn target(
        graphics: Rc<QuadPipelines>,
        width: u32,
        height: u32,
    ) -> Result<Self> {
        let mut texture = Self::unallocated(graphics, (width, height, true), Format::AR24, false)?;
        texture.attachment = true;

        texture.allocate()?;
        texture.attach()?;
        texture.bind()?;

        Ok(texture)
    }

    /// Whether this is a render target of `width` × `height` texels.
    pub(in super::super) fn is_target(&self, width: u32, height: u32) -> bool {
        !self.framebuffer.is_null() && self.dimensions == (width, height, true)
    }

    fn attach(&mut self) -> Result<()> {
        let (width, height, _) = self.dimensions;
        let info = FramebufferCreateInfo {
            render_pass: self.graphics.layer_pass,
            attachment_count: 1,
            p_attachments: &self.view,
            width,
            height,
            layers: 1,
            ..Default::default()
        };

        // SAFETY: the view is a BGRA8 color attachment of this size, matching the
        // single-attachment GENERAL-layout layer pass.
        unsafe {
            check(
                (self.graphics.functions.create_framebuffer)(
                    self.graphics.device.device,
                    &info,
                    null(),
                    &mut self.framebuffer,
                ),
                "vkCreateFramebuffer",
            )
        }
    }

    /// Records the barrier around a pass drawing this target: `before` orders the
    /// attachment writes after earlier uploads and reads, otherwise later reads
    /// after the writes.
    pub(in super::super) fn attachment_barrier(
        &self,
        command: Handle,
        recording: u64,
        before: bool,
    ) {
        let written = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
        let (src_access_mask, dst_access_mask) = if before {
            (
                VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_TRANSFER_WRITE_BIT,
                written,
            )
        } else {
            (written, VK_ACCESS_SHADER_READ_BIT)
        };

        let barrier = ImageMemoryBarrier {
            src_access_mask,
            dst_access_mask,
            old_layout: VK_IMAGE_LAYOUT_GENERAL,
            new_layout: VK_IMAGE_LAYOUT_GENERAL,
            src_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
            dst_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
            image: self.image(recording),
            subresource_range: color_range(),
            ..Default::default()
        };

        // SAFETY: callers record outside a render pass after `initialize` moved the
        // image to GENERAL, where it stays.
        unsafe { record_image_barrier(&self.graphics, command, &barrier) };
    }
}
