#[cfg(feature = "unit-tests")]
use crate::commit::dmabuf::sampled::mode::decide;
use crate::commit::dmabuf::sampled::mode::sampling;
use crate::render::gpu::dmabuf::ImportsPlacement as _;
use crate::{
    commit::{color::ColorSurfaceOps as _, dmabuf::lease::DmabufLeaseStateOps as _},
    state::State,
};
use stilra_color::ColorDescription;
use wayland_server::Resource;
use wm_buffer::dmabuf::Image;
use wm_core::layout::Rect;
#[cfg(feature = "unit-tests")]
use wm_gpu_model::dmabuf::Sampling;

use super::samples_current;

/// Repaint an unchanged attachment under its new color description.
pub(crate) fn refresh_color(state: &mut State, index: usize) {
    let surface = &mut state.surfaces[index];

    if !samples_current(&state.render.gpu, surface) {
        return;
    }

    let Some(buffer) = surface.dma.current.as_ref() else {
        return;
    };

    let image = buffer.data::<Image>().expect("sampled dma-buf data");
    surface
        .damage
        .add(Rect::new(0, 0, surface.image.w, surface.image.h));

    let adjust = !surface.captured && state.render.output_color.is_none();

    let placement = surface.scaling.placement;
    let mode = sampling(image, surface.current_color(), adjust).filter(|&mode| {
        let gpu = state.render.gpu.as_ref();
        gpu.is_some_and(|gpu| gpu.imports.places((buffer, image), mode, placement))
    });

    if let Some(mode) = mode {
        state
            .render
            .gpu
            .as_mut()
            .expect("sampled dma-buf renderer")
            .imports
            .stale
            .insert(surface.id, mode);
    } else {
        let buffer = buffer.clone();
        state.import_lease(index, &buffer);
    }
}

/// HDR output preserves the existing native-color and linear alpha blend paths.
pub(crate) fn restore_color_pixels(state: &mut State) {
    for index in 0..state.surfaces.len() {
        if *state.surfaces[index].current_color() != ColorDescription::default() {
            refresh_color(state, index);
        }
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    #[stilra_unit::test]
    fn half_float_is_always_converted_never_scaled() {
        let sdr = ColorDescription::default();

        for format in [b"AB4H", b"XB4H"] {
            assert_eq!(decide(format, false, &sdr, true), Some(Sampling::Convert));
            let scrgb = ColorDescription::scrgb();
            assert_eq!(
                decide(format, false, &scrgb, false),
                Some(Sampling::Convert)
            );
        }
    }

    #[stilra_unit::test]
    fn scrgb_is_linear_bt709_with_white_at_80_nits() {
        let scrgb = ColorDescription::scrgb();

        assert_eq!(scrgb.transfer, stilra_color::Transfer::Linear);
        assert_eq!(scrgb.primaries, stilra_color::Primaries::Srgb);
        assert_eq!(scrgb.luminance.reference_white, 80.);
        assert!(scrgb.luminance.max > scrgb.luminance.reference_white);
    }
}
