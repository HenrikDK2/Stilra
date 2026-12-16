//! Textures shared by the Vulkan SDR tuning and HDR encode passes.
use crate::state::State;
use std::{io::Result, rc::Rc, sync::Arc};
use stilra_color::IccGrid;
use stilra_sys_vulkan::vk::Uploads;
use wm_core::layout::Rect;

pub(super) const LUT: u32 = u32::MAX;

#[derive(Default)]
pub(super) struct Textures {
    response: Option<Rc<[u8; 1024]>>,
    cube: Option<Arc<IccGrid>>,
}

pub(super) fn cube(state: &State) -> Option<&Arc<IccGrid>> {
    state
        .render
        .sdr_output
        .as_ref()
        .and_then(|output| output.icc_grid())
        .or_else(|| state.render.output_color.as_ref()?.icc_grid())
}

impl Textures {
    pub(super) fn upload(&mut self, state: &State, uploads: &mut Uploads<'_>) -> Result<()> {
        let _icc = stilra_trace::profile::span!("icc");
        let cube = cube(state);

        if let Some(grid) = cube {
            let changed = self.cube.as_ref().is_none_or(|old| !Arc::ptr_eq(old, grid));
            let (side, texels) = grid.texels();
            uploads.color_cube(LUT, side, texels, changed)?;
        } else if let Some(output) = &state.render.sdr_output
            && (uploads.texture(LUT, 256, 1, false)?
                || self
                    .response
                    .as_ref()
                    .is_none_or(|lut| !Rc::ptr_eq(lut, &output.lut)))
        {
            uploads.write(
                LUT,
                super::scene::area(Rect::new(0, 0, 256, 1)),
                output.lut.as_slice(),
                &[],
            )?;
            self.response = Some(output.lut.clone());
        }

        self.cube = cube.cloned();

        Ok(())
    }
}
