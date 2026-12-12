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

/// Images needed by capture clients, independent of the display encoding.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CapturePlanes {
    Disabled,
    Scene,
    SceneAndPq,
}

impl Uploads<'_> {
    /// Download the changed scene region into packed rows in a persistent mapping.
    /// `damage` bounds all `regions`. The first download initializes the full
    /// image. Returns the bounds to use for exclusion patches.
    pub fn capture_output(
        &mut self,
        planes: CapturePlanes,
        damage: Option<Area>,
        regions: impl Iterator<Item = Area>,
    ) -> Result<Option<Area>> {
        let canvas = &mut self.canvas;

        if canvas.capture_area.is_some() {
            return Err(Error::other("duplicate capture readback"));
        }

        canvas.capture_planes = planes;

        if planes != CapturePlanes::SceneAndPq {
            // Reopening PQ must initialize all codes even after partial damage.
            canvas.capture_codes = None;
        }

        if planes == CapturePlanes::Disabled {
            canvas.capture = None;
            return Ok(None);
        }

        let Some(mut area) = damage else {
            return Ok(None);
        };

        let extent = canvas.target.extent;

        if !inside(area, canvas.full_readback_area()) {
            return Err(Error::other("readback damage outside the output"));
        }

        if canvas.capture.is_none() {
            area = canvas.full_readback_area();
            canvas.capture = Some(Staging::readback(
                canvas.target.graphics.clone(),
                extent.width as usize * extent.height as usize * BYTES_PER_CODE,
                VK_BUFFER_USAGE_TRANSFER_DST_BIT,
            )?);
            canvas.single_capture(area);
        } else if planes == CapturePlanes::Scene {
            canvas.pack_capture(area, regions)?;
        } else {
            canvas.single_capture(area);
        }

        canvas.capture_area = Some(area);

        Ok(Some(area))
    }
}

impl Canvas {
    pub(super) fn single_capture(&mut self, area: Area) {
        self.capture_copies.clear();
        self.capture_copies.push(download(area, 0));
    }

    /// Keep a single transfer command, packing each region into its own bytes.
    /// Even overlapping source rectangles then have disjoint destinations.
    fn pack_capture(&mut self, bounds: Area, regions: impl Iterator<Item = Area>) -> Result<()> {
        self.capture_copies.clear();
        let mut offset = 0;
        for region in regions {
            if !inside(region, bounds) {
                return Err(Error::other("readback region outside the damage"));
            }
            if bytes(region) >= bytes(bounds) - offset {
                self.single_capture(bounds);
                return Ok(());
            }
            self.capture_copies.push(download(region, offset));
            offset += bytes(region);
        }
        if self.capture_copies.len() < 2 {
            self.single_capture(bounds);
        }
        Ok(())
    }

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
            &[download(self.full_readback_area(), 0)],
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

    fn record_download(
        &self,
        image: Handle,
        layout: u32,
        staging: &Staging,
        copies: &[BufferImageCopy],
    ) {
        // SAFETY: image is transfer-readable. Each checked region fits within
        // the image, and its packed destination ends within staging.
        unsafe {
            (self.target.graphics.functions.download)(
                self.slot.command,
                image,
                layout,
                staging.buffer,
                copies.len() as u32,
                copies.as_ptr(),
            )
        };
    }

    pub(super) fn record_capture(&mut self) {
        if let (Some(staging), Some(area)) = (&self.capture, self.capture_area) {
            if let Some(scene) = &self.sdr {
                self.record_codes(scene.image, staging, &self.capture_copies);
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
                &self.capture_copies,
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

    /// Completed scene regions and packed BGRA rows. Call after the capture fence signals.
    pub fn captured_output(&self) -> Result<impl Iterator<Item = (Area, &[u8])>> {
        let (copies, data) = if self.capture_ready
            && let Some(staging) = &self.capture
        {
            self.completed()?;
            (self.capture_copies.as_slice(), staging.dump_bytes())
        } else {
            (&[][..], &[][..])
        };

        Ok(copies.iter().map(move |copy| {
            let area = Area {
                x: copy.image_offset.x,
                y: copy.image_offset.y,
                width: copy.image_extent.width,
                height: copy.image_extent.height,
            };
            let start = copy.buffer_offset as usize;
            (area, &data[start..start + bytes(area)])
        }))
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
        self.record_codes(image, &staging, &[download(self.full_readback_area(), 0)]);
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
        self.record_codes(image, &staging, &[download(self.full_readback_area(), 0)]);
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
        if self.capture_planes == CapturePlanes::SceneAndPq
            && let (Some(staging), Some(image), Some(mut area)) =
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

            self.record_codes(
                image,
                self.capture_codes.as_ref().unwrap(),
                &[download(area, 0)],
            );
            self.slot.gpu_boundary("gpu-capture-readback");
            self.capture_codes_area = Some(area);
        }

        Ok(())
    }

    fn record_codes(&self, image: Handle, staging: &Staging, copies: &[BufferImageCopy]) {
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

        self.record_download(image, VK_IMAGE_LAYOUT_GENERAL, staging, copies);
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

pub(super) fn inside(area: Area, bounds: Area) -> bool {
    area.width != 0
        && area.height != 0
        && area.x >= bounds.x
        && area.y >= bounds.y
        && i64::from(area.x) + i64::from(area.width)
            <= i64::from(bounds.x) + i64::from(bounds.width)
        && i64::from(area.y) + i64::from(area.height)
            <= i64::from(bounds.y) + i64::from(bounds.height)
}

fn bytes(area: Area) -> usize {
    area.width as usize * area.height as usize * BYTES_PER_CODE
}

fn download(area: Area, offset: usize) -> BufferImageCopy {
    BufferImageCopy {
        buffer_offset: offset as u64,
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
    }
}
