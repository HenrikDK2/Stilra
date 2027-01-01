//! Textures shared by the Vulkan SDR tuning and HDR encode passes.

use std::{io::Result, rc::Rc, sync::Arc};
use stilra_color::IccGrid;
use stilra_sys_vulkan_canvas::Uploads;
use wm_core_api::layout::Rect;
use wm_gpu::area;
use wm_view_model::sdr_stage::SdrOutput;

pub const SDR_LUT: u32 = u32::MAX;
pub const HDR_LUT: u32 = u32::MAX - 7;

#[derive(Default)]
pub struct Textures {
    response: Option<Rc<[u8; 1024]>>,
    sdr: Option<Arc<IccGrid>>,
    hdr: Option<Arc<IccGrid>>,
}

impl Textures {
    /// Uploads what the SDR stage `sdr` and the HDR output's grid `hdr` changed.
    #[inline]
    pub fn upload(
        &mut self,
        sdr: Option<&SdrOutput>,
        hdr: Option<&Arc<IccGrid>>,
        uploads: &mut Uploads<'_>,
    ) -> Result<()> {
        let _icc = stilra_trace::profile::span!("icc");
        let grid = sdr.and_then(|output| output.icc_grid());
        upload_cube(uploads, SDR_LUT, &mut self.sdr, grid)?;

        if let Some(output) = sdr.filter(|_| grid.is_none())
            && (uploads.texture(SDR_LUT, 256, 1, false)?
                || self
                    .response
                    .as_ref()
                    .is_none_or(|lut| !Rc::ptr_eq(lut, &output.lut)))
        {
            uploads.write(
                SDR_LUT,
                area(Rect::new(0, 0, 256, 1)),
                output.lut.as_slice(),
                &[],
            )?;
            self.response = Some(output.lut.clone());
        }

        upload_cube(uploads, HDR_LUT, &mut self.hdr, hdr)
    }
}

fn upload_cube(
    uploads: &mut Uploads<'_>,
    texture: u32,
    loaded: &mut Option<Arc<IccGrid>>,
    grid: Option<&Arc<IccGrid>>,
) -> Result<()> {
    if let Some(grid) = grid {
        let changed = loaded.as_ref().is_none_or(|old| !Arc::ptr_eq(old, grid));
        let (side, texels) = grid.texels();
        uploads.color_cube(texture, side, texels, changed)?;
    }

    *loaded = grid.cloned();
    Ok(())
}
