use crate::handlers::linux_dmabuf::Image;
use crate::state::State;
use stilra_color::ColorDescription;
use wayland_server::Resource;
use wm_core::layout::Rect;

use super::samples_current;

pub(super) fn signal_gain(image: &Image, color: &ColorDescription, adjust: bool) -> Option<f32> {
    if *color == ColorDescription::default() {
        return Some(1.);
    }

    match &image.format {
        b"AB24" | b"XB24" | b"AR24" | b"XR24" if adjust && color.is_sdr_passthrough() => Some(1.),
        _ => None,
    }
}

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
        .add(Rect::new(0, 0, surface.image_w, surface.image_h));

    let adjust = !surface.captured && state.render.output_color.is_none();

    if let Some(gain) = signal_gain(image, surface.current_color(), adjust) {
        state
            .render
            .gpu
            .as_mut()
            .expect("sampled dma-buf renderer")
            .imports
            .stale
            .insert(surface.id, gain);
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
