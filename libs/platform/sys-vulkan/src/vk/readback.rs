//! SDR and HDR readback for frame dumps and capture.
mod dump;

use super::constants::{
    VK_ACCESS_HOST_READ_BIT, VK_ACCESS_MEMORY_WRITE_BIT, VK_ACCESS_TRANSFER_READ_BIT,
    VK_ACCESS_TRANSFER_WRITE_BIT, VK_BUFFER_USAGE_TRANSFER_DST_BIT,
    VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_GENERAL,
    VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, VK_PIPELINE_STAGE_HOST_BIT,
    VK_PIPELINE_STAGE_TRANSFER_BIT, VK_QUEUE_FAMILY_IGNORED,
};
use super::ffi::*;
use super::staging::Staging;
use super::upload_region::region_copy;

use super::texture::{color_range, record_image_barrier};

use super::{Area, Canvas, LayerImage, Uploads};

use std::io::{Error, Result};
use std::ptr::null;

/// Bytes per BGRA8 pixel or A2R10G10B10 code word.
const BYTES_PER_CODE: usize = 4;

pub use stilra_sys_vulkan_api::vk::CapturePlanes;

/// The frame's download into host memory, for capture clients and frame dumps.
#[derive(Default)]
pub(super) struct Readback {
    /// The scene, kept mapped between frames.
    pub(super) staging: Option<Staging>,
    /// Bounds of what this submission writes to the mappings.
    pub(super) area: Option<Area>,
    /// The submission that writes `area` was made.
    pub(super) ready: bool,
    scene_initialized: bool,
    codes_initialized: bool,
    /// Packed BGRA regions. The same offsets drive transfer and host unpacking.
    pub(super) copies: Vec<BufferImageCopy>,
    pub(super) planes: CapturePlanes,
    pub(super) codes: Option<Staging>,
    codes_area: Option<Area>,
    /// Layers copied over the readback after the frame copy.
    pub(super) patches: Vec<LayerImage>,
}

impl Readback {
    pub(super) fn submitted(&mut self) {
        self.ready = self.area.is_some();
        self.scene_initialized |= self.ready;
        self.codes_initialized |= self.codes_area.is_some();
    }

    /// Forget the last frame's regions and keep the mappings.
    pub(super) fn rewind(&mut self) {
        self.area = None;
        self.copies.clear();
        self.ready = false;
        self.codes_area = None;
        self.patches.clear();
    }

    /// Drop the mappings, which have the size of the output.
    pub(super) fn release(&mut self) {
        self.scene_initialized = false;
        self.codes_initialized = false;
        self.staging = None;
        self.codes = None;
        self.ready = false;
        self.codes_area = None;
    }

    pub(super) fn single(&mut self, area: Area) {
        self.copies.clear();
        self.copies.push(region_copy(0, 0, area));
    }

    /// Keep a single transfer command, packing each region into its own bytes.
    /// Even overlapping source rectangles then have disjoint destinations.
    fn pack(&mut self, bounds: Area, regions: impl Iterator<Item = Area>) -> Result<()> {
        self.copies.clear();
        let mut offset = 0;
        for region in regions {
            if !inside(region, bounds) {
                return Err(Error::other("readback region outside the damage"));
            }
            if bytes(region) >= bytes(bounds) - offset {
                self.single(bounds);
                return Ok(());
            }
            self.copies.push(region_copy(offset as u64, 0, region));
            offset += bytes(region);
        }
        if self.copies.len() < 2 {
            self.single(bounds);
        }
        Ok(())
    }
}

impl Uploads<'_> {
    /// Whether a submitted frame initialized the scene mapping. Its first use covers
    /// the entire output, even if sparse damage happens to span both corners.
    pub fn has_capture_storage(&self) -> bool {
        self.canvas.capture.scene_initialized
    }

    /// Scene transfer regions selected by capture_output, before any later
    /// exclusion patch changes the packing to one bounding rectangle.
    pub fn capture_copy_count(&self) -> usize {
        if self.canvas.capture.area.is_some() {
            self.canvas.capture.copies.len()
        } else {
            0
        }
    }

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

        if canvas.capture.area.is_some() {
            return Err(Error::other("duplicate capture readback"));
        }

        canvas.capture.planes = planes;

        if planes != CapturePlanes::SceneAndPq {
            // Reopening PQ must initialize all codes even after partial damage.
            canvas.capture.codes = None;
            canvas.capture.codes_initialized = false;
        }

        if planes == CapturePlanes::Disabled {
            canvas.capture.release();
            canvas.release_hdr_capture();
            return Ok(None);
        }

        let Some(mut area) = damage else {
            return Ok(None);
        };

        let extent = canvas.target.extent;

        if !inside(area, canvas.visible()) {
            return Err(Error::other("readback damage outside the output"));
        }

        if canvas.capture.staging.is_none() {
            canvas.capture.staging = Some(Staging::readback(
                canvas.target.graphics.clone(),
                extent.width as usize * extent.height as usize * BYTES_PER_CODE,
                VK_BUFFER_USAGE_TRANSFER_DST_BIT,
            )?);
        }

        if !canvas.capture.scene_initialized {
            area = canvas.visible();
            canvas.capture.single(area);
        } else if planes == CapturePlanes::Scene {
            canvas.capture.pack(area, regions)?;
        } else {
            canvas.capture.single(area);
        }

        canvas.capture.area = Some(area);

        Ok(Some(area))
    }
}

impl Canvas {
    pub(super) fn record_download(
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
        if let (Some(staging), Some(area)) = (&self.capture.staging, self.capture.area) {
            if let Some(scene) = &self.sdr {
                let copies = self.local_copies(&self.capture.copies);
                self.record_codes(scene.storage.image, staging, &copies);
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
                &self.local_copies(&self.capture.copies),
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
        let (copies, data) = if self.capture.ready
            && let Some(staging) = &self.capture.staging
        {
            self.completed()?;
            (self.capture.copies.as_slice(), staging.dump_bytes())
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

    /// Completed PQ area and packed codes from the same submission as the BGRA scene.
    pub fn captured_codes(&self) -> Result<Option<(Area, &[u8])>> {
        if !self.capture.ready || self.capture.codes_area.is_none() {
            return Ok(None);
        }

        self.completed()?;

        Ok(captured_rows(
            self.capture.codes.as_ref(),
            self.capture.codes_area,
        ))
    }

    pub(super) fn record_capture_codes(&mut self) -> Result<()> {
        if self.capture.planes == CapturePlanes::SceneAndPq
            && let (Some(staging), Some(image), Some(mut area)) =
                (&self.capture.staging, self.code_image(), self.capture.area)
        {
            if self.capture.codes.is_none() {
                self.capture.codes = Some(Staging::readback(
                    self.target.graphics.clone(),
                    staging.len(),
                    VK_BUFFER_USAGE_TRANSFER_DST_BIT,
                )?);
            }

            if !self.capture.codes_initialized {
                area = self.visible();
            }
            self.record_codes(
                image,
                self.capture.codes.as_ref().expect("created above"),
                &[region_copy(0, 0, self.local(area))],
            );
            self.record_host_read_barrier();
            self.slot.gpu_boundary("gpu-capture-readback");
            self.capture.codes_area = Some(area);
        }

        Ok(())
    }

    pub(super) fn record_codes(
        &self,
        image: Handle,
        staging: &Staging,
        copies: &[BufferImageCopy],
    ) {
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
