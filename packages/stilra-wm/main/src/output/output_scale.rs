//! Output scales and positions (`wm_dispatch_base::output_cycle::scale`) and the HDR switches
//! (`wm_color_ops::hdr_switch`).
pub(crate) use wm_color_ops::hdr_switch::{reapply_hdr, set_named_hdr};
#[cfg(feature = "unit-tests")]
use {
    crate::output::effects::Effects,
    crate::state::State,
    wm_core::config::{NamedOutput, XwaylandScale},
};

#[cfg(feature = "unit-tests")]
pub fn set_output_scales(
    state: &mut State,
    scale_120: Option<u32>,
    named: &[NamedOutput],
    xwayland: XwaylandScale,
    startup: bool,
) {
    wm_dispatch_base::output_cycle::scale::set_output_scales::<Effects>(
        state, scale_120, named, xwayland, startup,
    );
}
