use super::dmabuf_texture::DmabufTexture;
use super::external::SampledImage;
use super::external::{ImageSize, Plane};
use super::ycbcr::Ycbcr;
use super::ycbcr::YcbcrPipelines;
use super::{Canvas, Format};
use std::io::{Error, Result};
use std::ptr::null_mut;
use std::rc::Rc;
use stilra_sys_vulkan_pipelines::pipeline_timing;
use stilra_sys_vulkan_resources::dmabuf_texture::Imported;

impl Canvas {
    /// Output size in pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.extent.width, self.extent.height)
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
        let graphics = self.graphics.clone();

        let ycbcr = match ycbcr.filter(|_| format.is_ycbcr()) {
            Some(ycbcr) => Some(self.ycbcr_pipelines(format, modifier, ycbcr)?),
            None if format.is_ycbcr() => return Err(Error::other("Y'CbCr without conversion")),
            None => None,
        };

        let image = SampledImage::import(&graphics.device, &size, format, modifier, planes)?;

        let mut imported = Imported {
            height: size.height,
            graphics,
            image,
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
        let timing = pipeline_timing::Measure::start();
        let mut cache = self.ycbcr.borrow_mut();
        let cached = cache.iter().find(|(held, _)| *held == key);

        if let Some(timing) = timing {
            timing.finish(Some((cached.is_some(), format.raw(), modifier)));
        }

        if let Some((_, pipelines)) = cached {
            return Ok(pipelines.clone());
        }

        let graphics = self.graphics.clone();
        let pipelines = Rc::new(YcbcrPipelines::new(
            graphics, format, modifier, ycbcr.0, ycbcr.1,
        )?);
        cache.push((key, pipelines.clone()));

        Ok(pipelines)
    }
}
