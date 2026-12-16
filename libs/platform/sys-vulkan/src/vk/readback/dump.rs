//! Explicit frame dumps use private staging and wait for completion. They
//! never replace the persistent mappings used by a running capture.
use super::super::constants::{
    VK_BUFFER_USAGE_TRANSFER_DST_BIT, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
    VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
};
use super::super::target::Layout;
use super::super::upload_region::region_copy;
use super::{BYTES_PER_CODE, Canvas, Staging};
use std::io::{Error, Result};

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
            &[region_copy(0, 0, self.full_readback_area())],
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
        self.record_codes(
            image,
            &staging,
            &[region_copy(0, 0, self.full_readback_area())],
        );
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
        self.record_codes(
            image,
            &staging,
            &[region_copy(0, 0, self.full_readback_area())],
        );
        self.record_host_read_barrier();
        self.release_pq();
        let submission = self.slot.submit();
        self.current = current;
        self.slot.wait()?;
        drop(submission?);

        Ok(Some(staging.dump_bytes().to_vec()))
    }
}
