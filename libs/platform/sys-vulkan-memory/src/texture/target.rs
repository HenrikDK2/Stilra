//! Surface textures the GPU draws instead of uploading: the SDR shadow of a
//! sampled HDR dma-buf (`Uploads::convert`).
use super::super::constants::{
    VK_ACCESS_COLOR_ATTACHMENT_READ_BIT, VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
    VK_ACCESS_SHADER_READ_BIT, VK_ACCESS_TRANSFER_WRITE_BIT, VK_FORMAT_A2R10G10B10_UNORM_PACK32,
    VK_FORMAT_B8G8R8A8_UNORM, VK_IMAGE_LAYOUT_GENERAL,
    VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
    VK_PIPELINE_STAGE_TRANSFER_BIT, VK_QUEUE_FAMILY_IGNORED,
};
use super::super::ffi::*;
use super::super::{Format, QuadPipelines};
use super::{Shape, Texture, color_range, record_image_barrier_stages};
use std::io::Result;
use std::rc::Rc;

impl Texture {
    /// A premultiplied BGRA8 texture that is also a `layer_pass` color attachment.
    pub fn target(graphics: Rc<QuadPipelines>, width: u32, height: u32) -> Result<Self> {
        Self::target_as(graphics, (width, height), Format::AR24)
    }

    /// A render target of `format`: BGRA8 on `layer_pass`, or A2R10G10B10
    /// (`Format::AR30`) on the ten-bit `hdr.pass`.
    pub fn target_as(
        graphics: Rc<QuadPipelines>,
        (width, height): (u32, u32),
        format: Format,
    ) -> Result<Self> {
        // The framebuffer must match its pass, so no other format is a target.
        let pass = match format.raw() {
            VK_FORMAT_A2R10G10B10_UNORM_PACK32 => graphics.hdr().pass(),
            VK_FORMAT_B8G8R8A8_UNORM => graphics.layer_pass(),
            _ => return Err(std::io::Error::other("not a render target format")),
        };

        let shape = Shape {
            width,
            height,
            alpha: true,
        };
        Self::create(graphics, shape, format, false, Some(pass))
    }

    /// Whether this is a render target of `width` × `height` texels.
    pub fn is_target(&self, width: u32, height: u32) -> bool {
        !self.framebuffer().is_null() && self.size == [width, height] && self.alpha
    }

    /// Records the barrier around a pass drawing this target: `before` orders the
    /// attachment writes after earlier uploads and reads, otherwise later reads
    /// after the writes.
    ///
    /// # Safety
    ///
    /// `command` must be recording on this texture's device, outside a render pass, after
    /// `initialize`.
    pub unsafe fn attachment_barrier(&self, command: Handle, recording: u64, before: bool) {
        let written = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
        let (src_stage, dst_stage, src_access_mask, dst_access_mask) = if before {
            (
                VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT | VK_PIPELINE_STAGE_TRANSFER_BIT,
                VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                VK_ACCESS_SHADER_READ_BIT | VK_ACCESS_TRANSFER_WRITE_BIT,
                written | VK_ACCESS_COLOR_ATTACHMENT_READ_BIT,
            )
        } else {
            (
                VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                written,
                VK_ACCESS_SHADER_READ_BIT,
            )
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
        unsafe {
            record_image_barrier_stages(
                &self.storage.graphics,
                command,
                src_stage,
                dst_stage,
                &barrier,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn a_format_without_a_render_pass_is_no_target() {
        let Ok(device) = crate::Device::open(0) else {
            eprintln!("skipped: no Vulkan device");
            return;
        };

        let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());

        assert!(Texture::target_as(graphics, (4, 4), Format::AB4H).is_err());
    }
}
