//! Scanout swapchains: a canvas that renders each frame into one of several exported
//! images, which KMS imports as framebuffers and shows after the frame's sync_file.
use super::constants::{
    VK_ACCESS_MEMORY_READ_BIT, VK_ACCESS_MEMORY_WRITE_BIT, VK_IMAGE_ASPECT_MEMORY_PLANE_0_BIT_EXT,
    VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_GENERAL, VK_IMAGE_LAYOUT_UNDEFINED,
    VK_QUEUE_FAMILY_FOREIGN_EXT,
};
use super::ffi::*;
use super::target::Layout;
use super::texture::{color_range, record_image_barrier};

use super::{Canvas, Format, OutputTarget, check};
use std::io::{Error, Result};
use std::os::fd::OwnedFd;

/// One exported swapchain image: what `DRM_IOCTL_MODE_ADDFB2` needs.
pub struct ScanoutImage {
    pub fd: OwnedFd,
    pub width: u32,
    pub height: u32,
    /// The modifier the driver picked among the allowed ones.
    pub modifier: u64,
    /// `(offset, pitch)` of each memory plane, first plane first; all in `fd`.
    pub planes: Vec<(u32, u32)>,
}

impl Canvas {
    /// Rebuilds size-dependent resources when a nested window changes size.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        if (width, height) != (self.target.extent.width, self.target.extent.height) {
            *self = Self::new(self.target.graphics.clone(), width, height)?;
        }

        Ok(())
    }

    /// Replaces the output target with `count` exportable images of `format`, each
    /// with a modifier from `allowed` (the scanout plane's modifiers for the format;
    /// `None` allows every exportable one). Textures stay; the first frame into each
    /// image must repaint the whole output.
    ///
    /// Images are released to the foreign queue family after every frame, so KMS may
    /// scan them out while the next frame renders into another one.
    pub fn make_scanout(
        &mut self,
        format: Format,
        allowed: Option<&[u64]>,
        count: usize,
    ) -> Result<()> {
        if !matches!(format, Format::XR24 | Format::AR24 | Format::XR30) {
            return Err(Error::other(
                "scanout target format needs its own render pass",
            ));
        }

        if count == 0 {
            return Err(Error::other("empty scanout swapchain"));
        }

        let graphics = self.target.graphics.clone();
        let Extent2D { width, height } = self.target.extent;
        let target =
            |_| OutputTarget::with_modifiers(graphics.clone(), width, height, format, allowed);

        let mut chain = (0..count).map(target).collect::<Result<Vec<_>>>()?;

        // The old target may still be in the frame in flight.
        self.slot.wait()?;

        if format == Format::XR30 {
            if !self.chain.is_empty() {
                // The old SDR attachment may still be on screen. PQ composition
                // needs a private SDR scene image while the old framebuffer retires.
                self.target = OutputTarget::new(graphics, width, height)?;
            }

            self.chain.clear();
            self.pq_chain = chain;
            self.hdr = None;
            self.current = 0;
            return Ok(());
        }

        self.pq_chain.clear();
        self.hdr = None;
        self.target = chain.remove(0);
        self.chain = std::iter::once(None)
            .chain(chain.into_iter().map(Some))
            .collect();
        self.current = 0;

        Ok(())
    }

    /// Appends one more exportable image of `format` to a scanout swapchain; its first
    /// frame repaints the whole output. Returns the new image's index.
    pub fn grow_scanout(&mut self, format: Format, allowed: Option<&[u64]>) -> Result<usize> {
        if self.targets() == 0 {
            return Err(Error::other("no scanout swapchain to grow"));
        }

        let Extent2D { width, height } = self.target.extent;
        let image = OutputTarget::with_modifiers(
            self.target.graphics.clone(),
            width,
            height,
            format,
            allowed,
        )?;

        if self.pq_chain.is_empty() {
            self.chain.push(Some(image));
        } else {
            self.pq_chain.push(image);
        }

        Ok(self.targets() - 1)
    }

    /// Frees the last swapchain image when the caller knows KMS no longer shows it and
    /// at least `keep` images remain. Returns whether one was freed.
    pub fn shrink_scanout(&mut self, keep: usize) -> bool {
        let last = self.targets().saturating_sub(1);

        if self.targets() <= keep.max(1) || last == self.current {
            return false;
        }

        if self.pq_chain.is_empty() {
            if let Some(Some(dropped)) = self.chain.pop()
                && let Some(hdr) = &mut self.hdr
            {
                hdr.forget_view(dropped.view);
            }
        } else {
            self.pq_chain.pop();
        }

        true
    }

    /// Swapchain images; zero for a single headless target.
    pub fn targets(&self) -> usize {
        self.chain.len().max(self.pq_chain.len())
    }

    /// Renders the next frame into image `index`. Its previous contents stay: the frame
    /// must repaint everything that changed since that image was last rendered.
    pub fn select(&mut self, index: usize) {
        if index < self.pq_chain.len() {
            self.current = index;
            return;
        }

        if index == self.current || index >= self.chain.len() {
            return;
        }

        let next = self.chain[index]
            .take()
            .expect("only the current slot is empty");
        let previous = std::mem::replace(&mut self.target, next);
        self.chain[self.current] = Some(previous);
        self.current = index;
    }

    fn target_at(&self, index: usize) -> Option<&OutputTarget> {
        if !self.pq_chain.is_empty() {
            self.pq_chain.get(index)
        } else if index == self.current {
            Some(&self.target)
        } else {
            self.chain.get(index)?.as_ref()
        }
    }

    /// Exports image `index` with its modifier and memory plane layout.
    pub fn export(&self, index: usize) -> Result<ScanoutImage> {
        let target = self
            .target_at(index)
            .ok_or_else(|| Error::other("no such scanout image"))?;

        target.scanout_image()
    }

    /// Records the barrier that makes the current target a color attachment owned by
    /// the graphics queue, from wherever the last frame left it.
    pub(super) fn enter_attachment(&mut self) {
        let attachment = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;

        match self.target.layout {
            Layout::Undefined => self.transition(VK_IMAGE_LAYOUT_UNDEFINED, attachment),
            Layout::Attachment => self.transition(attachment, attachment),
            Layout::Foreign => {
                self.ownership(self.target.image, VK_IMAGE_LAYOUT_GENERAL, attachment, true)
            }
        }

        self.pending_layout = Some(Layout::Attachment);
    }

    /// Hands a swapchain image to KMS after the frame; headless targets stay attachments.
    pub(super) fn leave_attachment(&mut self) {
        if self.chain.is_empty() {
            return;
        }

        self.ownership(
            self.target.image,
            VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
            VK_IMAGE_LAYOUT_GENERAL,
            false,
        );
        self.pending_layout = Some(Layout::Foreign);
    }

    pub(super) fn acquire_pq(&self) {
        let Some(target) = self.pq_chain.get(self.current) else {
            return;
        };

        let general = VK_IMAGE_LAYOUT_GENERAL;

        match target.layout {
            Layout::Undefined => {
                self.transition_image(target.image, VK_IMAGE_LAYOUT_UNDEFINED, general)
            }
            Layout::Foreign => self.ownership(target.image, general, general, true),
            Layout::Attachment => unreachable!("PQ images leave every submission in GENERAL"),
        }
    }

    pub(super) fn release_pq(&mut self) {
        if let Some(target) = self.pq_chain.get(self.current) {
            self.ownership(
                target.image,
                VK_IMAGE_LAYOUT_GENERAL,
                VK_IMAGE_LAYOUT_GENERAL,
                false,
            );
            self.pending_pq_layout = Some((self.current, Layout::Foreign));
        }
    }

    /// Applies layout transitions recorded for the current command buffer once
    /// its submission succeeds, so an aborted `Paint` cannot desync image state.
    pub(super) fn commit_layouts(&mut self) {
        if let Some(layout) = self.pending_layout.take() {
            self.target.layout = layout;
        }

        if let Some((index, layout)) = self.pending_pq_layout.take()
            && let Some(target) = self.pq_chain.get_mut(index)
        {
            target.layout = layout;
        }
    }

    /// Records a queue family ownership transfer: from the foreign family to this queue
    /// (`acquire`), or the release back.
    fn ownership(&self, image: Handle, old_layout: u32, new_layout: u32, acquire: bool) {
        let family = self.target.graphics.device.family;
        let memory_access = VK_ACCESS_MEMORY_READ_BIT | VK_ACCESS_MEMORY_WRITE_BIT;

        let (source, destination) = if acquire {
            (VK_QUEUE_FAMILY_FOREIGN_EXT, family)
        } else {
            (family, VK_QUEUE_FAMILY_FOREIGN_EXT)
        };

        let barrier = ImageMemoryBarrier {
            src_access_mask: if acquire { 0 } else { memory_access },
            dst_access_mask: if acquire { memory_access } else { 0 },
            old_layout,
            new_layout,
            src_queue_family_index: source,
            dst_queue_family_index: destination,
            image,
            subresource_range: color_range(),
            ..Default::default()
        };

        // SAFETY: recorded outside render passes on the owning queue; `old_layout` is
        // the layout the previous frame left, and the foreign family is valid because
        // the device enables VK_EXT_queue_family_foreign with DRM format modifiers.
        unsafe { record_image_barrier(&self.target.graphics, self.slot.command, &barrier) };
    }
}

impl OutputTarget {
    /// The dma-buf, chosen modifier and memory plane layout of this image.
    fn scanout_image(&self) -> Result<ScanoutImage> {
        if !self.shared {
            return Err(Error::other("output target has private memory"));
        }

        let device = self.graphics.device.device;
        let functions = &self.graphics.functions;
        let mut properties = ImageDrmFormatModifierPropertiesEXT::default();

        // SAFETY: the image was created with DRM format modifier tiling; the output
        // struct has the Vulkan layout.
        unsafe {
            check(
                (self
                    .graphics
                    .device
                    .modifier_fns
                    .as_ref()
                    .ok_or_else(|| Error::other("missing DRM modifier support"))?
                    .image_modifier)(device, self.image, &mut properties),
                "vkGetImageDrmFormatModifierPropertiesEXT",
            )?;
        }

        let modifier = properties.drm_format_modifier;
        let plane_count = self
            .graphics
            .device
            .modifier_properties(self.format.raw())
            .iter()
            .find(|candidate| candidate.drm_format_modifier == modifier)
            .map_or(1, |candidate| candidate.drm_format_modifier_plane_count);

        let mut planes = Vec::new();

        for index in 0..plane_count.min(4) {
            let subresource = ImageSubresource {
                aspect_mask: VK_IMAGE_ASPECT_MEMORY_PLANE_0_BIT_EXT << index,
                ..Default::default()
            };

            let mut layout = SubresourceLayout::default();

            // SAFETY: the plane index is below the modifier's memory plane count.
            unsafe {
                (functions.subresource_layout)(device, self.image, &subresource, &mut layout)
            };

            let offset = layout.offset.try_into().map_err(Error::other)?;
            let pitch = layout.row_pitch.try_into().map_err(Error::other)?;
            planes.push((offset, pitch));
        }

        Ok(ScanoutImage {
            fd: self.export_dmabuf()?,
            width: self.extent.width,
            height: self.extent.height,
            modifier,
            planes,
        })
    }
}
