//! Transfer commands and barriers recorded into a work's command buffer.
use super::*;

/// The single mip level and array layer of a color image.
pub(super) fn color_subresource_range() -> ImageSubresourceRange {
    ImageSubresourceRange {
        aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
        level_count: 1,
        layer_count: 1,
        ..Default::default()
    }
}

/// Copy the whole color image to or from a tightly packed buffer.
#[cfg(any(test, feature = "flow-client"))]
pub(super) fn full_image_region(width: u32, height: u32) -> BufferImageCopy {
    BufferImageCopy {
        image_subresource: ImageSubresourceLayers {
            aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
            layer_count: 1,
            ..Default::default()
        },
        image_extent: Extent3D {
            width,
            height,
            depth: 1,
        },
        ..Default::default()
    }
}

/// Source and destination pipeline stage masks of a barrier.
pub(super) struct Stages {
    pub(super) source: u32,
    pub(super) destination: u32,
}

impl Work {
    /// Record a pipeline barrier with one image barrier and an optional global memory barrier.
    ///
    /// # Safety
    ///
    /// `self.cmd` must be recording, and `image_barrier` must name an image this
    /// work owns.
    pub(super) unsafe fn pipeline_barrier(
        &self,
        stages: Stages,
        memory_barrier: Option<&MemoryBarrier>,
        image_barrier: &ImageMemoryBarrier,
    ) {
        let (memory_barrier_count, memory_barriers) = match memory_barrier {
            Some(barrier) => (1, from_ref(barrier)),
            None => (0, null()),
        };

        // SAFETY: caller guarantees a recording command buffer and a live image;
        // barrier pointers borrow from the arguments for the duration of the call.
        unsafe {
            (self.functions.barrier)(
                self.cmd,
                stages.source,
                stages.destination,
                0,
                memory_barrier_count,
                memory_barriers,
                0,
                null(),
                1,
                image_barrier,
            );
        }
    }

    /// Acquire the image from its foreign owner, copy it into the host buffer,
    /// make the transfer visible to host reads and release the image back.
    /// `regions` cover every plane (`planes::copy_regions`).
    pub(super) fn record_copy(&self, regions: &[BufferImageCopy]) {
        let acquire = ImageMemoryBarrier {
            src_queue_family_index: VK_QUEUE_FAMILY_FOREIGN_EXT,
            dst_queue_family_index: self.dev.family,
            old_layout: VK_IMAGE_LAYOUT_GENERAL,
            new_layout: VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
            dst_access_mask: VK_ACCESS_TRANSFER_READ_BIT,
            image: self.image,
            subresource_range: color_subresource_range(),
            ..Default::default()
        };

        let release = ImageMemoryBarrier {
            src_queue_family_index: self.dev.family,
            dst_queue_family_index: VK_QUEUE_FAMILY_FOREIGN_EXT,
            old_layout: VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
            new_layout: VK_IMAGE_LAYOUT_GENERAL,
            src_access_mask: VK_ACCESS_TRANSFER_READ_BIT,
            dst_access_mask: VK_ACCESS_NONE,
            ..acquire
        };

        let host_visibility = MemoryBarrier {
            src_access_mask: VK_ACCESS_TRANSFER_WRITE_BIT,
            dst_access_mask: VK_ACCESS_HOST_READ_BIT,
            ..Default::default()
        };

        // SAFETY: recording on the owning queue; the image is a validated import
        // and the buffer holds every region (`HostLayout`). The foreign owner
        // uses GENERAL layout.
        unsafe {
            let acquire_stages = Stages {
                source: VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT,
                destination: VK_PIPELINE_STAGE_TRANSFER_BIT,
            };

            self.pipeline_barrier(acquire_stages, None, &acquire);

            (self.functions.copy)(
                self.cmd,
                self.image,
                VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                self.buffer,
                regions.len() as u32,
                regions.as_ptr(),
            );

            let release_stages = Stages {
                source: VK_PIPELINE_STAGE_TRANSFER_BIT,
                destination: VK_PIPELINE_STAGE_HOST_BIT,
            };

            self.pipeline_barrier(release_stages, Some(&host_visibility), &release);
        }
    }
}
