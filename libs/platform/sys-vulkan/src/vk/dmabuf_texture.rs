//! Client dma-bufs the canvas samples in place: no upload, no copy.
use super::constants::{
    VK_COMPONENT_SWIZZLE_IDENTITY, VK_COMPONENT_SWIZZLE_ONE, VK_IMAGE_LAYOUT_GENERAL,
};
use super::external::{ImageSize, Plane, SampledImage};
use super::ffi::*;
use super::pipelines::{VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, VK_IMAGE_VIEW_TYPE_2D};
use super::texture::color_range;
use super::ycbcr::{Ycbcr, YcbcrPipelines};
use super::{Canvas, Format, QuadPipelines, check};
use std::io::{Error, Result};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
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
pub struct DmabufTexture(pub(super) Rc<Imported>);

impl DmabufTexture {
    /// Whether [`DmabufDraw::linear`](super::DmabufDraw::linear) can filter this image.
    pub fn filters_linear(&self) -> bool {
        !self.0.sets[LINEAR].is_null()
    }
}

pub(super) struct Imported {
    pub height: u32,
    graphics: Rc<QuadPipelines>,
    pub image: SampledImage,
    /// The dma-buf, for its implicit fences.
    fd: OwnedFd,
    /// Views indexed by `OPAQUE` and `ALPHA`.
    views: [Handle; 2],
    /// Descriptor pool holding exactly `sets`.
    pool: Handle,
    /// Combined image sampler sets over `views`, same indices: nearest, then linear ones.
    /// The linear ones stay null for formats the device cannot filter.
    sets: [Handle; 4],
    /// Conversion and pipelines of a Y'CbCr image: one view and one set,
    /// sampled through the conversion's immutable sampler.
    ycbcr: Option<Rc<YcbcrPipelines>>,
}

impl Imported {
    pub fn fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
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
    pub fn ycbcr(&self) -> Option<&YcbcrPipelines> {
        self.ycbcr.as_deref()
    }

    /// Creates one view per alpha mode. Y'CbCr views sample through the
    /// conversion, which requires identity swizzles; Y'CbCr has no alpha, so
    /// both views read alpha as one.
    fn create_views(&mut self, format: Format) -> Result<()> {
        let device = self.graphics.device.device;
        let functions = &self.graphics.functions;

        let swizzles = match &self.ycbcr {
            Some(_) => [VK_COMPONENT_SWIZZLE_IDENTITY; 2],
            None => [VK_COMPONENT_SWIZZLE_ONE, VK_COMPONENT_SWIZZLE_IDENTITY],
        };

        let conversion = SamplerYcbcrConversionInfo {
            conversion: self
                .ycbcr
                .as_ref()
                .map_or(null_mut(), |ycbcr| ycbcr.conversion),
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
        let device = self.graphics.device.device;
        let functions = &self.graphics.functions;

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
            .map_or(self.graphics.set_layout, |ycbcr| ycbcr.set_layout);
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
                        self.graphics.sampler
                    } else {
                        self.graphics.linear_sampler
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

impl Canvas {
    /// Output size in pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.target.extent.width, self.target.extent.height)
    }

    /// Imports the modifier `planes` of one dma-buf for sampling in place.
    /// Y'CbCr formats need `ycbcr`, the conversion to R'G'B'; packed RGB
    /// ignores it. Fails when the device cannot sample this format, modifier,
    /// plane count, conversion or size from a dma-buf; callers then copy the
    /// pixels instead.
    pub fn import_dmabuf(
        &self,
        size: ImageSize,
        format: Format,
        modifier: u64,
        planes: &[Plane<'_>],
        ycbcr: Option<Ycbcr>,
    ) -> Result<DmabufTexture> {
        self.import_sited(
            size,
            format,
            modifier,
            planes,
            ycbcr.map(|conversion| (conversion, false)),
        )
    }

    /// Imports a 4:2:0 image with chroma on the second luma row of each pair.
    pub fn import_bottom_sited(
        &self,
        size: ImageSize,
        format: Format,
        modifier: u64,
        planes: &[Plane<'_>],
        conversion: Ycbcr,
    ) -> Result<DmabufTexture> {
        self.import_sited(size, format, modifier, planes, Some((conversion, true)))
    }

    fn import_sited(
        &self,
        size: ImageSize,
        format: Format,
        modifier: u64,
        planes: &[Plane<'_>],
        ycbcr: Option<(Ycbcr, bool)>,
    ) -> Result<DmabufTexture> {
        let graphics = self.target.graphics.clone();

        let ycbcr = match ycbcr.filter(|_| format.is_ycbcr()) {
            Some(ycbcr) => Some(self.ycbcr_pipelines(format, modifier, ycbcr)?),
            None if format.is_ycbcr() => return Err(Error::other("Y'CbCr without conversion")),
            None => None,
        };

        let image = SampledImage::import(&graphics.device, &size, format, modifier, planes)?;
        let fd = planes[0].fd.try_clone_to_owned()?;

        let mut imported = Imported {
            height: size.height,
            graphics,
            image,
            fd,
            views: [null_mut(); 2],
            pool: null_mut(),
            sets: [null_mut(); 4],
            ycbcr,
        };

        let linear =
            imported.ycbcr.is_none() && imported.graphics.device.filters_linear(format, modifier);
        imported.create_views(format)?;
        imported.bind(linear)?;

        Ok(DmabufTexture(Rc::new(imported)))
    }

    /// The cached pipelines sampling `format` with `ycbcr`, created on first use.
    fn ycbcr_pipelines(
        &self,
        format: Format,
        modifier: u64,
        ycbcr: (Ycbcr, bool),
    ) -> Result<Rc<YcbcrPipelines>> {
        let key = (format, modifier, ycbcr);
        let timing = super::pipeline_timing::Measure::start();
        let mut cache = self.ycbcr.borrow_mut();
        let cached = cache.iter().find(|(held, _)| *held == key);

        if let Some(timing) = timing {
            timing.finish(Some((cached.is_some(), format.raw(), modifier)));
        }

        if let Some((_, pipelines)) = cached {
            return Ok(pipelines.clone());
        }

        let graphics = self.target.graphics.clone();
        let pipelines = Rc::new(YcbcrPipelines::new(
            graphics, format, modifier, ycbcr.0, ycbcr.1,
        )?);
        cache.push((key, pipelines.clone()));

        Ok(pipelines)
    }
}

impl Drop for Imported {
    fn drop(&mut self) {
        let device = self.graphics.device.device;
        let functions = &self.graphics.functions;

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
