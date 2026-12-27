//! Import of a packed RGB dma-buf as an image the renderer samples in place.
use super::*;

/// Sampled image bound to dma-buf memory. The memory keeps its own reference
/// to the dma-buf, so the image stays valid after the client closes its fds.
pub(in crate::vk) struct SampledImage {
    work: Work,
    pub(in crate::vk) storage: Storage,
}

impl SampledImage {
    /// Import `planes` with `modifier` as a sampled image. Fails for formats,
    /// modifiers, plane counts and sizes the device cannot sample from a dma-buf,
    /// and on devices without foreign queue family support.
    pub(in crate::vk) fn import(
        dev: &Rc<Device>,
        size: &ImageSize,
        format: Format,
        modifier: u64,
        planes: &[Plane<'_>],
    ) -> Result<Self> {
        let mut work = Work::new(dev)?;
        let usage = VK_IMAGE_USAGE_SAMPLED_BIT;
        let storage = work.import_image(size, format, modifier, planes, usage)?;

        Ok(Self { work, storage })
    }

    pub(in crate::vk) fn image(&self) -> Handle {
        self.work.image
    }

    /// Queue family that owns the image while the renderer samples it.
    pub(in crate::vk) fn family(&self) -> u32 {
        self.work.dev.family
    }
}

/// `VK_QUEUE_FAMILY_FOREIGN_EXT`: owner of a client image outside a frame.
pub(in crate::vk) const FOREIGN_FAMILY: u32 = VK_QUEUE_FAMILY_FOREIGN_EXT;
