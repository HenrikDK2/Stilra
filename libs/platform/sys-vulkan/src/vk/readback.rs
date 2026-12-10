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

use super::{Area, Canvas, Uploads};

use std::io::{Error, Result};
use std::ptr::null;

/// `VK_ACCESS_TRANSFER_READ_BIT` from vulkan_core.h.
const VK_ACCESS_TRANSFER_READ_BIT: u32 = 0x800;

/// `VK_BUFFER_USAGE_TRANSFER_DST_BIT` from vulkan_core.h.
const VK_BUFFER_USAGE_TRANSFER_DST_BIT: u32 = 0x2;

/// Bytes per BGRA8 pixel or A2R10G10B10 code word.
const BYTES_PER_CODE: usize = 4;

impl Uploads<'_> {
    /// Download the changed scene region into packed rows in a persistent mapping.
    /// The first download initializes the full image and returns its area.
    pub fn capture_output(&mut self, enabled: bool, damage: Option<Area>) -> Result<Option<Area>> {
        let canvas = &mut self.canvas;

        if !enabled {
            canvas.capture = None;
            canvas.capture_codes = None;
            return Ok(None);
        }

        let Some(mut area) = damage else {
            return Ok(None);
        };

        let extent = canvas.target.extent;

        if area.x < 0
            || area.y < 0
            || area.width == 0
            || area.height == 0
            || area.width > extent.width.saturating_sub(area.x as u32)
            || area.height > extent.height.saturating_sub(area.y as u32)
        {
            return Err(Error::other("readback damage outside the output"));
        }

        if canvas.capture.is_none() {
            area = canvas.full_readback_area();
            canvas.capture = Some(Staging::readback(
                canvas.target.graphics.clone(),
                extent.width as usize * extent.height as usize * BYTES_PER_CODE,
                VK_BUFFER_USAGE_TRANSFER_DST_BIT,
            )?);
        }

        canvas.capture_area = Some(area);

        Ok(Some(area))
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
        let staging = Staging::readback(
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
        self.record_download(
            self.target.image,
            VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
            &staging,
            self.full_readback_area(),
        );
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

    fn full_readback_area(&self) -> Area {
        let extent = self.target.extent;

        Area {
            x: 0,
            y: 0,
            width: extent.width,
            height: extent.height,
        }
    }

    fn record_download(&self, image: Handle, layout: u32, staging: &Staging, area: Area) {
        let copy = BufferImageCopy {
            buffer_offset: 0,
            buffer_row_length: 0,
            image_subresource: ImageSubresourceLayers {
                aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
                layer_count: 1,
                ..Default::default()
            },
            image_offset: Offset3D {
                x: area.x,
                y: area.y,
                z: 0,
            },
            image_extent: Extent3D {
                width: area.width,
                height: area.height,
                depth: 1,
            },
            buffer_image_height: 0,
        };

        // SAFETY: image is in a transfer-readable layout. The selected rectangle
        // is within the image and fits, packed, at the beginning of staging.
        unsafe {
            (self.target.graphics.functions.download)(
                self.slot.command,
                image,
                layout,
                staging.buffer,
                1,
                &copy,
            )
        };
    }

    pub(super) fn record_capture(&mut self) {
        if let (Some(staging), Some(area)) = (&self.capture, self.capture_area) {
            if let Some(scene) = &self.sdr {
                self.record_codes(scene.image, staging, area);
                self.record_capture_patches(staging, area);
                self.record_host_read_barrier();
                self.slot.gpu_boundary("gpu-capture-readback");
                return;
            }

            self.transition(
                VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
            );
            self.record_download(
                self.target.image,
                VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                staging,
                area,
            );
            self.transition(
                VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
            );
            self.record_capture_patches(staging, area);
            self.record_host_read_barrier();
            self.slot.gpu_boundary("gpu-capture-readback");
        }
    }

    /// Completed scene area and packed BGRA rows. Call after the capture fence signals.
    pub fn captured_output(&self) -> Result<Option<(Area, &[u8])>> {
        if !self.capture_ready {
            return Ok(None);
        }

        self.completed()?;

        Ok(captured_rows(self.capture.as_ref(), self.capture_area))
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
        let staging = Staging::readback(graphics.clone(), size, VK_BUFFER_USAGE_TRANSFER_DST_BIT)?;

        self.slot.begin()?;
        self.acquire_pq();
        self.record_codes(image, &staging, self.full_readback_area());
        self.record_host_read_barrier();
        self.release_pq();
        let submission = self.slot.submit();
        self.slot.wait()?;
        drop(submission?);

        Ok(Some(staging.dump_bytes().to_vec()))
    }

    /// Test hook: synchronous dump of PQ swapchain image `index` itself (not the shared
    /// code image `dump_codes` prefers); `None` without a PQ swapchain or index.
    pub fn dump_chain_codes(&mut self, index: usize) -> Result<Option<Vec<u8>>> {
        let Some(image) = self.pq_chain.get(index).map(|target| target.image) else {
            return Ok(None);
        };

        self.slot.wait()?;

        let extent = self.target.extent;
        let size = extent.width as usize * extent.height as usize * BYTES_PER_CODE;
        let graphics = self.target.graphics.clone();
        let staging = Staging::readback(graphics, size, VK_BUFFER_USAGE_TRANSFER_DST_BIT)?;
        let current = std::mem::replace(&mut self.current, index);

        self.slot.begin()?;
        self.acquire_pq();
        self.record_codes(image, &staging, self.full_readback_area());
        self.record_host_read_barrier();
        self.release_pq();
        let submission = self.slot.submit();
        self.current = current;
        self.slot.wait()?;
        drop(submission?);

        Ok(Some(staging.dump_bytes().to_vec()))
    }

    /// Completed PQ area and packed codes from the same submission as the BGRA scene.
    pub fn captured_codes(&self) -> Result<Option<(Area, &[u8])>> {
        if !self.capture_ready || self.capture_codes_area.is_none() {
            return Ok(None);
        }

        self.completed()?;

        Ok(captured_rows(
            self.capture_codes.as_ref(),
            self.capture_codes_area,
        ))
    }

    pub(super) fn record_capture_codes(&mut self) -> Result<()> {
        if let (Some(staging), Some(image), Some(mut area)) =
            (&self.capture, self.code_image(), self.capture_area)
        {
            if self.capture_codes.is_none() {
                area = self.full_readback_area();
                self.capture_codes = Some(Staging::readback(
                    self.target.graphics.clone(),
                    staging.len(),
                    VK_BUFFER_USAGE_TRANSFER_DST_BIT,
                )?);
            }

            self.record_codes(image, self.capture_codes.as_ref().unwrap(), area);
            self.slot.gpu_boundary("gpu-capture-readback");
            self.capture_codes_area = Some(area);
        }

        Ok(())
    }

    fn record_codes(&self, image: Handle, staging: &Staging, area: Area) {
        let graphics = &self.target.graphics;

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

        // SAFETY: recording outside any pass; the code image stays in GENERAL.
        unsafe {
            record_image_barrier(graphics, self.slot.command, &barrier);
        }

        self.record_download(image, VK_IMAGE_LAYOUT_GENERAL, staging, area);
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

fn captured_rows(staging: Option<&Staging>, area: Option<Area>) -> Option<(Area, &[u8])> {
    let staging = staging?;
    let area = area?;
    let len = area.width as usize * area.height as usize * BYTES_PER_CODE;

    Some((area, &staging.dump_bytes()[..len]))
}
