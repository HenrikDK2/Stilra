//! Synchronous PQ readback and host visibility for frame dumps.
use super::Canvas;
use super::ffi::*;
use super::staging::Staging;
use super::texture::{
    VK_ACCESS_HOST_READ_BIT, VK_ACCESS_MEMORY_WRITE_BIT, VK_ACCESS_TRANSFER_WRITE_BIT,
    VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_GENERAL, VK_PIPELINE_STAGE_HOST_BIT,
    VK_PIPELINE_STAGE_TRANSFER_BIT, VK_QUEUE_FAMILY_IGNORED, color_range, record_image_barrier,
};

use std::io::Result;
use std::ptr::null;

/// `VK_ACCESS_TRANSFER_READ_BIT` from vulkan_core.h.
const VK_ACCESS_TRANSFER_READ_BIT: u32 = 0x800;

/// `VK_BUFFER_USAGE_TRANSFER_DST_BIT` from vulkan_core.h.
const VK_BUFFER_USAGE_TRANSFER_DST_BIT: u32 = 0x2;

/// Bytes per A2R10G10B10 code word.
const BYTES_PER_CODE: usize = 4;

impl Canvas {
    /// Synchronous dump of the PQ code image as native XRGB2101010 words;
    /// `None` until an HDR frame was submitted.
    pub fn dump_codes(&mut self) -> Result<Option<Vec<u8>>> {
        let Some(image) = self.code_image() else {
            return Ok(None);
        };

        self.slot.wait()?;

        let extent = self.target.extent;
        let size = extent.width as usize * extent.height as usize * BYTES_PER_CODE;
        let graphics = self.target.graphics.clone();
        let staging = Staging::new(graphics.clone(), size, VK_BUFFER_USAGE_TRANSFER_DST_BIT)?;

        self.slot.begin()?;
        self.acquire_pq();

        let barrier = ImageMemoryBarrier {
            src_access_mask: VK_ACCESS_MEMORY_WRITE_BIT,
            dst_access_mask: VK_ACCESS_TRANSFER_READ_BIT,
            old_layout: VK_IMAGE_LAYOUT_GENERAL,
            new_layout: VK_IMAGE_LAYOUT_GENERAL,
            src_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
            dst_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
            image,
            subresource_range: color_range(),
            ..Default::default()
        };

        let copy = BufferImageCopy {
            image_subresource: ImageSubresourceLayers {
                aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
                layer_count: 1,
                ..Default::default()
            },
            image_extent: Extent3D {
                width: extent.width,
                height: extent.height,
                depth: 1,
            },
            ..Default::default()
        };

        // SAFETY: recording outside any pass; the code image stays in GENERAL,
        // and staging holds exactly its tightly packed words.
        unsafe {
            record_image_barrier(&graphics, self.slot.command, &barrier);
            (graphics.functions.download)(
                self.slot.command,
                image,
                VK_IMAGE_LAYOUT_GENERAL,
                staging.buffer,
                1,
                &copy,
            );
        }

        self.record_host_read_barrier();
        self.release_pq();

        let submission = self.slot.submit();
        self.slot.wait()?;
        drop(submission?);

        Ok(Some(staging.dump_bytes().to_vec()))
    }

    /// Records a barrier making transfer writes visible to host reads.
    pub(super) fn record_host_read_barrier(&self) {
        let host = MemoryBarrier {
            src_access_mask: VK_ACCESS_TRANSFER_WRITE_BIT,
            dst_access_mask: VK_ACCESS_HOST_READ_BIT,
            ..Default::default()
        };

        // SAFETY: transfer writes become visible to host reads after fence
        // completion. One memory barrier, no buffer or image barriers.
        unsafe {
            (self.target.graphics.functions.barrier)(
                self.slot.command,
                VK_PIPELINE_STAGE_TRANSFER_BIT,
                VK_PIPELINE_STAGE_HOST_BIT,
                0,
                1,
                &host,
                0,
                null(),
                0,
                null(),
            )
        };
    }
}
