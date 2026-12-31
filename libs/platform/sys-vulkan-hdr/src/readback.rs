//! SDR and HDR readback for frame dumps and capture.
use crate::prelude::*;
use stilra_sys_vulkan_frame::readback_state::bytes;
pub mod dump;

use super::constants::{
    VK_ACCESS_MEMORY_WRITE_BIT, VK_ACCESS_TRANSFER_READ_BIT, VK_BUFFER_USAGE_TRANSFER_DST_BIT,
    VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_GENERAL,
    VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, VK_QUEUE_FAMILY_IGNORED,
};
use super::ffi::*;
use super::staging::Staging;
use super::upload_region::region_copy;

use super::texture::{color_range, record_image_barrier};

use super::{Area, Canvas, Uploads};

use std::io::{Error, Result};

/// Bytes per BGRA8 pixel or A2R10G10B10 code word.
const BYTES_PER_CODE: usize = 4;

pub use stilra_sys_vulkan_frame::readback_state::Readback;
pub use stilra_sys_vulkan_frame::readback_state::{CapturePlanes, inside};

/// `Uploads` methods of this module.
pub trait UploadsReadback {
    /// Whether a submitted frame initialized the scene mapping. Its first use covers
    /// the entire output, even if sparse damage happens to span both corners.
    fn has_capture_storage(&self) -> bool;

    /// Scene transfer regions selected by capture_output, before any later
    /// exclusion patch changes the packing to one bounding rectangle.
    fn capture_copy_count(&self) -> usize;

    /// Download the changed scene region into packed rows in a persistent mapping.
    /// `damage` bounds all `regions`. The first download initializes the full
    /// image. Returns the bounds to use for exclusion patches.
    fn capture_output(
        &mut self,
        planes: CapturePlanes,
        damage: Option<Area>,
        regions: impl Iterator<Item = Area>,
    ) -> Result<Option<Area>>;
}

impl UploadsReadback for Uploads<'_> {
    #[inline]
    fn has_capture_storage(&self) -> bool {
        self.canvas.capture.scene_initialized
    }

    #[inline]
    fn capture_copy_count(&self) -> usize {
        if self.canvas.capture.area.is_some() {
            self.canvas.capture.copies.len()
        } else {
            0
        }
    }

    fn capture_output(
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

        let extent = canvas.extent;

        if !inside(area, canvas.visible()) {
            return Err(Error::other("readback damage outside the output"));
        }

        if canvas.capture.staging.is_none() {
            canvas.capture.staging = Some(Staging::readback(
                canvas.graphics.clone(),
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

/// `Canvas` methods of this module.
pub trait CanvasReadback {
    /// # Safety
    /// `image` belongs to this device, is in `layout`, holds every region of
    /// `copies`, and `staging` holds what they write.
    unsafe fn record_download(
        &self,
        image: Handle,
        layout: u32,
        staging: &Staging,
        copies: &[BufferImageCopy],
    );

    fn record_capture(&mut self);

    /// Completed scene regions and packed BGRA rows. Call after the capture fence signals.
    fn captured_output(&self) -> Result<impl Iterator<Item = (Area, &[u8])>>;

    /// Completed PQ area and packed codes from the same submission as the BGRA scene.
    fn captured_codes(&self) -> Result<Option<(Area, &[u8])>>;

    fn record_capture_codes(&mut self) -> Result<()>;

    /// # Safety
    /// `image` is a code image of this device in `GENERAL`, holding every region of
    /// `copies`, and `staging` holds what they write.
    unsafe fn record_codes(&self, image: Handle, staging: &Staging, copies: &[BufferImageCopy]);
}

impl CanvasReadback for Canvas {
    unsafe fn record_download(
        &self,
        image: Handle,
        layout: u32,
        staging: &Staging,
        copies: &[BufferImageCopy],
    ) {
        // SAFETY: image is transfer-readable. Each checked region fits within
        // the image, and its packed destination ends within staging.
        unsafe {
            (self.graphics.functions().download)(
                self.slot.command(),
                image,
                layout,
                staging.buffer(),
                copies.len() as u32,
                copies.as_ptr(),
            )
        };
    }

    fn record_capture(&mut self) {
        if let (Some(staging), Some(area)) = (&self.capture.staging, self.capture.area) {
            if let Some(scene) = &self.sdr {
                let copies = self.local_copies(&self.capture.copies);
                // SAFETY: the code image is this canvas's, in GENERAL, and staging was sized for the copies.
                unsafe {
                    self.record_codes(scene.storage.image(), staging, &copies);
                };
                self.record_capture_patches(staging, area);
                self.record_host_read_barrier();
                self.slot.gpu_boundary("gpu-capture-readback");
                return;
            }

            let Some(target) = &self.target else {
                return;
            };

            let image = target.image();
            self.transition(
                VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
            );
            // SAFETY: the image belongs to this canvas in the stated layout, and staging was sized for the copies.
            unsafe {
                self.record_download(
                    image,
                    VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                    staging,
                    &self.local_copies(&self.capture.copies),
                );
            };
            self.transition(
                VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
            );
            self.record_capture_patches(staging, area);
            self.record_host_read_barrier();
            self.slot.gpu_boundary("gpu-capture-readback");
        }
    }

    fn captured_output(&self) -> Result<impl Iterator<Item = (Area, &[u8])>> {
        let (copies, data) = if self.capture.ready
            && let Some(staging) = &self.capture.staging
        {
            self.completed()?;
            // SAFETY: `completed` waited for the capture copies.
            (self.capture.copies.as_slice(), unsafe {
                staging.dump_bytes()
            })
        } else {
            (&[][..], &[][..])
        };

        Ok(copies.iter().map(move |copy| {
            let area = copy_area(copy);
            let start = copy.buffer_offset as usize;
            (area, &data[start..start + bytes(area)])
        }))
    }

    fn captured_codes(&self) -> Result<Option<(Area, &[u8])>> {
        if !self.capture.ready || self.capture.codes_area.is_none() {
            return Ok(None);
        }

        self.completed()?;

        Ok(captured_rows(
            self.capture.codes.as_ref(),
            self.capture.codes_area,
        ))
    }

    fn record_capture_codes(&mut self) -> Result<()> {
        if self.capture.planes == CapturePlanes::SceneAndPq
            && let (Some(staging), Some(image), Some(mut area)) =
                (&self.capture.staging, self.code_image(), self.capture.area)
        {
            if self.capture.codes.is_none() {
                self.capture.codes = Some(Staging::readback(
                    self.graphics.clone(),
                    staging.len(),
                    VK_BUFFER_USAGE_TRANSFER_DST_BIT,
                )?);
            }

            if !self.capture.codes_initialized {
                area = self.visible();
            }

            // SAFETY: the code image is this canvas's, in GENERAL, and staging was sized for the copies.
            unsafe {
                self.record_codes(
                    image,
                    self.capture.codes.as_ref().expect("created above"),
                    &[region_copy(0, 0, self.local(area))],
                );
            };
            self.record_host_read_barrier();
            self.slot.gpu_boundary("gpu-capture-readback");
            self.capture.codes_area = Some(area);
        }

        Ok(())
    }

    unsafe fn record_codes(&self, image: Handle, staging: &Staging, copies: &[BufferImageCopy]) {
        let graphics = &self.graphics;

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
            record_image_barrier(graphics, self.slot.command(), &barrier);
        }

        // SAFETY: the image belongs to this canvas in the stated layout, and staging was sized for the copies.
        unsafe {
            self.record_download(image, VK_IMAGE_LAYOUT_GENERAL, staging, copies);
        };
    }
}

/// The image rectangle a transfer region reads.
#[inline]
pub fn copy_area(copy: &BufferImageCopy) -> Area {
    Area {
        x: copy.image_offset.x,
        y: copy.image_offset.y,
        width: copy.image_extent.width,
        height: copy.image_extent.height,
    }
}

fn captured_rows(staging: Option<&Staging>, area: Option<Area>) -> Option<(Area, &[u8])> {
    let staging = staging?;
    let area = area?;
    let len = area.width as usize * area.height as usize * BYTES_PER_CODE;

    // SAFETY: callers read after the capture fence signalled.
    Some((area, &unsafe { staging.dump_bytes() }[..len]))
}
