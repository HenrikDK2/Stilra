//! What the shared LUT textures hold for this frame's `State`.
use crate::state::State;
use std::{io::Result, rc::Rc, sync::Arc};
use stilra_color::IccGrid;
use stilra_sys_vulkan::vk::Uploads;
use wm_core::layout::Rect;
pub(super) use wm_gpu_model::luts::{HDR_LUT, SDR_LUT, Textures};

pub(super) fn hdr_cube(state: &State) -> Option<&Arc<IccGrid>> {
    state.render.output_color.as_ref()?.icc_grid()
}

pub(super) fn upload(
    textures: &mut Textures,
    state: &State,
    uploads: &mut Uploads<'_>,
) -> Result<()> {
    let _icc = stilra_trace::profile::span!("icc");
    let sdr = state.render.sdr_output.as_deref();
    let grid = sdr.and_then(|output| output.icc_grid());
    upload_cube(uploads, SDR_LUT, &mut textures.sdr, grid)?;

    if let Some(output) = sdr.filter(|_| grid.is_none())
        && (uploads.texture(SDR_LUT, 256, 1, false)?
            || textures
                .response
                .as_ref()
                .is_none_or(|lut| !Rc::ptr_eq(lut, &output.lut)))
    {
        uploads.write(
            SDR_LUT,
            super::scene::area(Rect::new(0, 0, 256, 1)),
            output.lut.as_slice(),
            &[],
        )?;
        textures.response = Some(output.lut.clone());
    }

    upload_cube(uploads, HDR_LUT, &mut textures.hdr, hdr_cube(state))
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
