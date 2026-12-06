//! SDR and HDR readback for frame dumps and capture.
use super::ffi::*;
use super::staging::Staging;
use super::target::Layout;
use super::texture::{
    VK_ACCESS_HOST_READ_BIT, VK_ACCESS_MEMORY_WRITE_BIT, VK_ACCESS_TRANSFER_WRITE_BIT,
    VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_GENERAL,
    VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, VK_PIPELINE_STAGE_HOST_BIT,
    VK_PIPELINE_STAGE_TRANSFER_BIT, VK_QUEUE_FAMILY_IGNORED, color_range, record_image_barrier,
};

use super::{Canvas, Uploads};

use std::io::{Error, Result};
use std::ptr::null;

/// `VK_ACCESS_TRANSFER_READ_BIT` from vulkan_core.h.
const VK_ACCESS_TRANSFER_READ_BIT: u32 = 0x800;

/// `VK_BUFFER_USAGE_TRANSFER_DST_BIT` from vulkan_core.h.
const VK_BUFFER_USAGE_TRANSFER_DST_BIT: u32 = 0x2;

/// Bytes per BGRA8 pixel or A2R10G10B10 code word.
const BYTES_PER_CODE: usize = 4;

impl Uploads<'_> {
    /// Include a tightly packed copy of the scene in the ordinary frame submission.
    pub fn capture_output(&mut self, enabled: bool) -> Result<()> {
        let canvas = &mut self.canvas;

        if !enabled {
            canvas.capture = None;
            canvas.capture_codes = None;
        } else if canvas.capture.is_none() {
            let extent = canvas.target.extent;
            let size = extent.width as usize * extent.height as usize * BYTES_PER_CODE;
            canvas.capture = Some(Staging::new(
                canvas.target.graphics.clone(),
                size,
                VK_BUFFER_USAGE_TRANSFER_DST_BIT,
            )?);
        }

        Ok(())
    }
}

impl Canvas {
    /// Synchronous explicit dump. Normal presentation never maps the attachment.
    pub fn dump(&mut self) -> Result<Vec<u8>> {
        if self.target.layout == Layout::Undefined {
            return Err(Error::other("output has no submitted frame"));
        }

        self.slot.wait()?;

        let extent = self.target.extent;
        let size = extent.width as usize * extent.height as usize * BYTES_PER_CODE;
        let staging = Staging::new(
            self.target.graphics.clone(),
            size,
            VK_BUFFER_USAGE_TRANSFER_DST_BIT,
        )?;

        self.slot.begin()?;
        self.enter_attachment();
        self.transition(
            VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
            VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
        );
        self.record_download(&staging);
        self.transition(
            VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
            VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
        );
        self.leave_attachment();
        self.record_host_read_barrier();

        let submission = self.slot.submit();
        self.slot.wait()?;
        drop(submission?);

        Ok(staging.dump_bytes().to_vec())
    }

    /// Records a copy of the whole attachment into `staging`, tightly packed.
    /// The attachment must be in `TRANSFER_SRC_OPTIMAL` layout.
    fn record_download(&self, staging: &Staging) {
        let extent = self.target.extent;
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

        // SAFETY: staging has exactly enough space for tightly packed BGRA8, mip zero.
        unsafe {
            (self.target.graphics.functions.download)(
                self.slot.command,
                self.target.image,
                VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                staging.buffer,
                1,
                &copy,
            )
        };
    }

    pub(super) fn record_capture(&self) {
        if let Some(staging) = &self.capture {
            if let Some(scene) = &self.sdr {
                self.record_codes(scene.image, staging);
                self.record_host_read_barrier();
                return;
            }

            self.transition(
                VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
            );
            self.record_download(staging);
            self.transition(
                VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
            );
            self.record_host_read_barrier();
        }
    }

    /// Completed BGRA scene from the last capture submission. Call after its fence signals.
    pub fn captured_output(&self) -> Result<Option<&[u8]>> {
        if !self.capture_ready {
            return Ok(None);
        }

        self.completed()?;

        Ok(self.capture.as_ref().map(Staging::dump_bytes))
    }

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
        self.record_codes(image, &staging);
        self.record_host_read_barrier();
        self.release_pq();
        let submission = self.slot.submit();
        self.slot.wait()?;
        drop(submission?);

        Ok(Some(staging.dump_bytes().to_vec()))
    }

    /// Completed PQ codes from the same submission as the captured BGRA scene.
    pub fn captured_codes(&self) -> Result<Option<&[u8]>> {
        if !self.capture_ready || !self.codes_recorded {
            return Ok(None);
        }

        self.completed()?;

        Ok(self.capture_codes.as_ref().map(Staging::dump_bytes))
    }

    pub(super) fn record_capture_codes(&mut self) -> Result<()> {
        if let (Some(staging), Some(image)) = (&self.capture, self.code_image()) {
            if self.capture_codes.is_none() {
                self.capture_codes = Some(Staging::new(
                    self.target.graphics.clone(),
                    staging.len(),
                    VK_BUFFER_USAGE_TRANSFER_DST_BIT,
                )?);
            }

            self.record_codes(image, self.capture_codes.as_ref().unwrap());
            self.codes_recorded = true;
        }

        Ok(())
    }

    fn record_codes(&self, image: Handle, staging: &Staging) {
        let graphics = &self.target.graphics;
        let extent = self.target.extent;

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
            record_image_barrier(graphics, self.slot.command, &barrier);
            (graphics.functions.download)(
                self.slot.command,
                image,
                VK_IMAGE_LAYOUT_GENERAL,
                staging.buffer,
                1,
                &copy,
            );
        }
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
