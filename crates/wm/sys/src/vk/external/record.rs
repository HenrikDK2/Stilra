use super::*;
const FOREIGN: u32 = u32::MAX - 2;
pub(super) fn color() -> ImageSubresourceRange {
    ImageSubresourceRange {
        aspect_mask: 1,
        level_count: 1,
        layer_count: 1,
        ..Default::default()
    }
}

impl Work {
    pub(super) fn record_copy(&self, width: u32, height: u32) {
        let acquire = ImageMemoryBarrier {
            src_queue_family_index: FOREIGN,
            dst_queue_family_index: self.dev.family,
            old_layout: 1,
            new_layout: 6,
            dst_access_mask: 0x800,
            image: self.image,
            subresource_range: color(),
            ..Default::default()
        };
        let release = ImageMemoryBarrier {
            src_queue_family_index: self.dev.family,
            dst_queue_family_index: FOREIGN,
            old_layout: 6,
            new_layout: 1,
            src_access_mask: 0x800,
            dst_access_mask: 0,
            ..acquire
        };
        let region = BufferImageCopy {
            image_subresource: ImageSubresourceLayers {
                aspect_mask: 1,
                layer_count: 1,
                ..Default::default()
            },
            image_extent: Extent3D {
                width,
                height,
                depth: 1,
            },
            ..Default::default()
        };
        let host = MemoryBarrier {
            src_access_mask: 0x1000,
            dst_access_mask: 0x2000,
            ..Default::default()
        };
        // SAFETY: recording on owning queue; validated packed image and equally sized destination.
        // Foreign owner uses GENERAL layout. Transfer writes become visible to host reads.
        unsafe {
            (self.f.barrier)(self.cmd, 1, 0x1000, 0, 0, null(), 0, null(), 1, &acquire);
            (self.f.copy)(self.cmd, self.image, 6, self.buffer, 1, &region);
            (self.f.barrier)(
                self.cmd,
                0x1000,
                0x4000,
                0,
                1,
                &host,
                0,
                null(),
                1,
                &release,
            );
        }
    }
}
