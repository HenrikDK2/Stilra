//! Explicit frame dumps use private staging and wait for completion. They
//! never replace the persistent mappings used by a running capture.
use super::super::constants::{
    VK_BUFFER_USAGE_TRANSFER_DST_BIT, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
    VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
};
use super::super::target::Layout;
use super::super::upload_region::region_copy;
use super::{BYTES_PER_CODE, Canvas, Staging};
use crate::prelude::*;
use std::io::{Error, Result};
use std::os::fd::OwnedFd;

/// `Canvas` methods of this module.
pub trait CanvasDump {
    /// Synchronous explicit dump. Normal presentation never maps the attachment.
    fn dump(&mut self) -> Result<Vec<u8>>;

    /// Synchronous dump of the PQ code image as native XRGB2101010 words;
    /// `None` until an HDR frame was submitted.
    fn dump_codes(&mut self) -> Result<Option<Vec<u8>>>;

    /// Test hook: synchronous dump of PQ swapchain image `index` itself (not the shared
    /// code image `dump_codes` prefers); `None` without a PQ swapchain or index.
    fn dump_chain_codes(&mut self, index: usize) -> Result<Option<Vec<u8>>>;

    /// Waits for a dump's transfer into `staging` and copies the bytes out. A failed
    /// wait (timeout or lost device) leaves the device free to write `staging`, so
    /// the slot keeps it until the fence is reset, or leaks it with the slot.
    fn await_dump(&mut self, submission: Result<OwnedFd>, staging: Staging) -> Result<Vec<u8>>;
}

impl CanvasDump for Canvas {
    fn dump(&mut self) -> Result<Vec<u8>> {
        let Some(target) = &self.target else {
            return Err(Error::other("output has no submitted frame"));
        };
        if target.layout() == Layout::Undefined {
            return Err(Error::other("output has no submitted frame"));
        }

        self.slot.wait()?;

        let extent = self.extent;
        let size = extent.width as usize * extent.height as usize * BYTES_PER_CODE;
        let staging = Staging::readback(
            self.graphics.clone(),
            size,
            VK_BUFFER_USAGE_TRANSFER_DST_BIT,
        )?;

        self.slot.begin()?;
        self.pending_layout = None;
        self.pending_pq_layout = None;
        self.enter_attachment();
        self.transition(
            VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
            VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
        );
        let image = self.target.as_ref().expect("checked above").image();
        // SAFETY: the image belongs to this canvas in the stated layout, and staging was sized for the copies.
        unsafe {
            self.record_download(
                image,
                VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                &staging,
                &[region_copy(0, 0, self.local(self.visible()))],
            );
        };
        self.transition(
            VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
            VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
        );
        self.leave_attachment();
        self.record_host_read_barrier();

        let submission = self.slot.submit();
        if self.slot.queued() {
            self.commit_layouts();
        }
        self.await_dump(submission, staging)
    }

    fn dump_codes(&mut self) -> Result<Option<Vec<u8>>> {
        if !self.hdr.as_ref().is_some_and(|stage| stage.written)
            || self
                .pq_chain
                .get(self.current)
                .is_some_and(|target| target.layout() == Layout::Undefined)
        {
            return Ok(None);
        }
        let Some(image) = self.code_image() else {
            return Ok(None);
        };

        self.slot.wait()?;

        let extent = self.extent;
        let size = extent.width as usize * extent.height as usize * BYTES_PER_CODE;
        let graphics = self.graphics.clone();
        let staging = Staging::readback(graphics, size, VK_BUFFER_USAGE_TRANSFER_DST_BIT)?;

        self.slot.begin()?;
        self.pending_layout = None;
        self.pending_pq_layout = None;
        self.acquire_pq();
        // SAFETY: the code image is this canvas's, in GENERAL, and staging was sized for the copies.
        unsafe {
            self.record_codes(
                image,
                &staging,
                &[region_copy(0, 0, self.local(self.visible()))],
            );
        };
        self.record_host_read_barrier();
        self.release_pq();
        let submission = self.slot.submit();
        if self.slot.queued() {
            self.commit_layouts();
        }
        self.await_dump(submission, staging).map(Some)
    }

    fn dump_chain_codes(&mut self, index: usize) -> Result<Option<Vec<u8>>> {
        let Some(image) = self
            .pq_chain
            .get(index)
            .filter(|target| target.layout() != Layout::Undefined)
            .map(|target| target.image())
        else {
            return Ok(None);
        };

        self.slot.wait()?;

        let extent = self.extent;
        let size = extent.width as usize * extent.height as usize * BYTES_PER_CODE;
        let graphics = self.graphics.clone();
        let staging = Staging::readback(graphics, size, VK_BUFFER_USAGE_TRANSFER_DST_BIT)?;
        self.slot.begin()?;
        let current = std::mem::replace(&mut self.current, index);
        self.pending_layout = None;
        self.pending_pq_layout = None;
        self.acquire_pq();
        // SAFETY: the code image is this canvas's, in GENERAL, and staging was sized for the copies.
        unsafe {
            self.record_codes(
                image,
                &staging,
                &[region_copy(0, 0, self.local(self.visible()))],
            );
        };
        self.record_host_read_barrier();
        self.release_pq();
        let submission = self.slot.submit();
        if self.slot.queued() {
            self.commit_layouts();
        }
        self.current = current;
        self.await_dump(submission, staging).map(Some)
    }

    fn await_dump(&mut self, submission: Result<OwnedFd>, staging: Staging) -> Result<Vec<u8>> {
        if let Err(error) = self.slot.wait() {
            // SAFETY: `begin` released the previous holder once its work completed.
            unsafe { self.slot.hold_unfinished_read(Box::new(staging)) };
            return Err(error);
        }

        drop(submission?);

        // SAFETY: the wait above completed the transfer into all of it.
        Ok(unsafe { staging.dump_bytes() }.to_vec())
    }
}

#[cfg(test)]
pub mod tests;
