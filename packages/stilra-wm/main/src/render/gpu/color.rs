//! What the shared LUT textures hold for this frame's `State`.
use crate::state::State;
use std::{io::Result, sync::Arc};
use stilra_color::IccGrid;
use stilra_sys_vulkan::vk::Uploads;
pub(super) use wm_gpu_model::luts::{HDR_LUT, SDR_LUT, Textures};

pub(super) fn hdr_cube(state: &State) -> Option<&Arc<IccGrid>> {
    state.render.output_color.as_ref()?.icc_grid()
}

#[inline]
pub(super) fn upload(
    textures: &mut Textures,
    state: &State,
    uploads: &mut Uploads<'_>,
) -> Result<()> {
    let sdr = state.render.sdr_output.as_deref();
    textures.upload(sdr, hdr_cube(state), uploads)
}
