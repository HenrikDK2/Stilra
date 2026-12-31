//! Client dma-bufs the canvas samples in place: no upload, no copy.
use super::constants::{
    VK_COMPONENT_SWIZZLE_IDENTITY, VK_COMPONENT_SWIZZLE_ONE, VK_IMAGE_LAYOUT_GENERAL,
};
use super::external::SampledImage;
use super::ffi::*;
use super::pipelines::{VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, VK_IMAGE_VIEW_TYPE_2D};
use super::texture::color_range;
use super::ycbcr::YcbcrPipelines;
use super::{Format, QuadPipelines, check};
use std::io::Result;
use std::ptr::{null, null_mut};
use std::rc::Rc;

// `VkComponentSwizzle` values from vulkan_core.h.

/// Index of the view and set that sample alpha as one (XRGB).
const OPAQUE: usize = 0;

/// Index of the view and set that sample the alpha channel.
const ALPHA: usize = 1;

/// Offset of the linearly filtered sets.
const LINEAR: usize = 2;

/// A client dma-buf imported as a sampled image, shared by every frame that
/// draws it. Clones are cheap; the image is freed with the last clone, and the
/// canvas keeps a clone until each frame that drew it completes.
///
/// Between frames the image belongs to the foreign queue family, in `GENERAL`
/// layout; each frame acquires and releases it (`Uploads::dmabuf`).
#[derive(Clone)]
pub struct DmabufTexture(pub(crate) Rc<Imported>);

impl DmabufTexture {
    pub fn new(imported: Imported) -> Self {
        Self(Rc::new(imported))
    }

    /// Observes when the last clone and the last frame drop the image.
    #[inline]
    pub fn downgrade(&self) -> std::rc::Weak<Imported> {
        Rc::downgrade(&self.0)
    }

    #[inline]
    pub fn imported(&self) -> &Imported {
        &self.0
    }

    /// Whether [`DmabufDraw::linear`](super::DmabufDraw::linear) can filter this image.
    #[inline]
    pub fn filters_linear(&self) -> bool {
        !self.0.sets[LINEAR].is_null()
    }
}

pub struct Imported {
    pub(crate) height: u32,
    pub(crate) graphics: Rc<QuadPipelines>,
    pub(crate) image: SampledImage,
    /// Views indexed by `OPAQUE` and `ALPHA`.
    pub(crate) views: [Handle; 2],
    /// Descriptor pool holding exactly `sets`.
    pub(crate) pool: Handle,
    /// Combined image sampler sets over `views`, same indices: nearest, then linear ones.
    /// The linear ones stay null for formats the device cannot filter.
    pub(crate) sets: [Handle; 4],
    /// Conversion and pipelines of a Y'CbCr image: one view and one set,
    /// sampled through the conversion's immutable sampler.
    pub(crate) ycbcr: Option<Rc<YcbcrPipelines>>,
}

impl Imported {
    #[inline]
    pub fn height(&self) -> u32 {
        self.height
    }

    #[inline]
    pub fn graphics(&self) -> &Rc<QuadPipelines> {
        &self.graphics
    }

    #[inline]
    pub fn image(&self) -> &SampledImage {
        &self.image
    }

    /// Creates the views and descriptor sets over `image`.
    /// # Safety
    /// `image` was imported on `graphics`' device in `format` with `modifier`, and
    /// `ycbcr` was built for them.
    pub unsafe fn new(
        graphics: Rc<QuadPipelines>,
        image: SampledImage,
        ycbcr: Option<Rc<YcbcrPipelines>>,
        height: u32,
        format: Format,
        modifier: u64,
    ) -> Result<Self> {
        let mut imported = Self {
            height,
            graphics,
            image,
            views: [null_mut(); 2],
            pool: null_mut(),
            sets: [null_mut(); 4],
            ycbcr,
        };

        let linear =
            imported.ycbcr.is_none() && imported.graphics.device().filters_linear(format, modifier);
        imported.create_views(format)?;
        imported.bind(linear)?;
        Ok(imported)
    }

    /// Descriptor set sampling the alpha channel, or alpha as one, between texels when
    /// `linear` and the device can.
    pub fn set(&self, alpha: bool, linear: bool) -> Handle {
        let view = if alpha { ALPHA } else { OPAQUE };
        let filtered = self.sets[view + LINEAR];

        if linear && !filtered.is_null() {
            filtered
        } else {
            self.sets[view]
        }
    }

    /// Graphics state of a Y'CbCr texture; `None` for packed RGB.
    #[inline]
    pub fn ycbcr(&self) -> Option<&YcbcrPipelines> {
        self.ycbcr.as_deref()
    }

    /// Creates one view per alpha mode. Y'CbCr views sample through the
    /// conversion, which requires identity swizzles; Y'CbCr has no alpha, so
    /// both views read alpha as one.
    fn create_views(&mut self, format: Format) -> Result<()> {
        let device = self.graphics.device().device();
        let functions = &self.graphics.functions();

        let swizzles = match &self.ycbcr {
            Some(_) => [VK_COMPONENT_SWIZZLE_IDENTITY; 2],
            None => [VK_COMPONENT_SWIZZLE_ONE, VK_COMPONENT_SWIZZLE_IDENTITY],
        };

        let conversion = SamplerYcbcrConversionInfo {
            conversion: self
                .ycbcr
                .as_ref()
                .map_or(null_mut(), |ycbcr| ycbcr.conversion()),
            ..Default::default()
        };

        let chain = match &self.ycbcr {
            Some(_) => std::ptr::from_ref(&conversion).cast(),
            None => null(),
        };

        for (view, alpha) in self.views.iter_mut().zip(swizzles) {
            let info = ImageViewCreateInfo {
                p_next: chain,
                image: self.image.image(),
                view_type: VK_IMAGE_VIEW_TYPE_2D,
                format: format.raw(),
                components: ComponentMapping {
                    a: alpha,
                    ..Default::default()
                },
                subresource_range: color_range(),
                ..Default::default()
            };

            // SAFETY: the image has bound memory, one color level and one layer;
            // `view` receives the handle and this texture destroys it.
            unsafe {
                check(
                    (functions.create_view)(device, &info, null(), view),
                    "vkCreateImageView",
                )?;
            }
        }

        Ok(())
    }

    /// Creates the descriptor pool and points each set at its view.
    fn bind(&mut self, linear: bool) -> Result<()> {
        let device = self.graphics.device().device();
        let functions = &self.graphics.functions();

        // A Y'CbCr descriptor may take one sampler per plane, up to three.
        let per_set = if self.ycbcr.is_some() { 3 } else { 1 };
        let count: u32 = if linear { 4 } else { 2 };
        let size = DescriptorPoolSize {
            descriptor_type: VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
            descriptor_count: count * per_set,
        };

        let pool = DescriptorPoolCreateInfo {
            max_sets: count,
            pool_size_count: 1,
            p_pool_sizes: &size,
            ..Default::default()
        };

        let set_layout = self
            .ycbcr
            .as_ref()
            .map_or(self.graphics.set_layout(), |ycbcr| ycbcr.set_layout());
        let layouts = [set_layout; 4];

        // SAFETY: the pool holds as many combined image samplers as `count`
        // sets need. The views and the samplers outlive the sets, and frames
        // sample the image in GENERAL layout. Y'CbCr sets ignore the written
        // sampler: their layout holds the immutable conversion sampler.
        unsafe {
            check(
                (functions.create_descriptors)(device, &pool, null(), &mut self.pool),
                "vkCreateDescriptorPool",
            )?;

            let allocate = DescriptorSetAllocateInfo {
                descriptor_pool: self.pool,
                descriptor_set_count: count,
                p_set_layouts: layouts.as_ptr(),
                ..Default::default()
            };

            check(
                (functions.allocate_set)(device, &allocate, self.sets.as_mut_ptr()),
                "vkAllocateDescriptorSets",
            )?;

            for (index, set) in self.sets.iter().take(count as usize).enumerate() {
                let image = DescriptorImageInfo {
                    sampler: if index < LINEAR {
                        self.graphics.sampler()
                    } else {
                        self.graphics.linear_sampler()
                    },
                    image_view: self.views[index % LINEAR],
                    image_layout: VK_IMAGE_LAYOUT_GENERAL,
                };

                let write = WriteDescriptorSet {
                    dst_set: *set,
                    descriptor_count: 1,
                    descriptor_type: VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
                    p_image_info: &image,
                    ..Default::default()
                };

                (functions.update_set)(device, 1, &write, 0, null());
            }
        }

        Ok(())
    }
}

impl Drop for Imported {
    fn drop(&mut self) {
        let device = self.graphics.device().device();
        let functions = &self.graphics.functions();

        // SAFETY: the canvas keeps a clone until every frame that drew this
        // texture completes, or construction failed before use. Destroy calls
        // accept null handles. The image and its memory drop after this, with
        // the `image` field.
        unsafe {
            (functions.destroy_descriptors)(device, self.pool, null());

            for view in self.views {
                (functions.destroy_view)(device, view, null());
            }
        }
    }
}
