use crate::commit::color::ColorSurfaceOps as _;
use crate::commit::dmabuf::lease::DmabufLeaseStateOps as _;
use crate::state::State;
use stilra_color::ColorDescription;
use wayland_server::Resource;
use wm_buffer::dmabuf::Image;
use wm_core::layout::Rect;

use super::samples_current;

/// How the Vulkan renderer draws a dma-buf it samples in place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Sampling {
    /// Draw the buffer as is, scaled by an electrical RGB gain.
    Gain(f32),
    /// Draw an SDR shadow the GPU converts from the buffer each commit
    /// (`super::shadow`), and the buffer itself in output space on HDR outputs.
    Convert,
}

/// `Gain` where `signal_gain` allows it; `Convert` for other packed RGB buffers:
/// ten-bit buffers and those whose description needs a color transform.
pub(super) fn sampling(image: &Image, color: &ColorDescription, adjust: bool) -> Option<Sampling> {
    decide(&image.format, image.yuv.is_some(), color, adjust)
}

/// `sampling` for a buffer of DRM `format`, Y'CbCr or not.
pub(super) fn decide(
    format: &[u8; 4],
    yuv: bool,
    color: &ColorDescription,
    adjust: bool,
) -> Option<Sampling> {
    let packed = !yuv
        && matches!(
            format,
            b"AR24" | b"XR24" | b"AB24" | b"XB24" | b"AR30" | b"XR30" | b"AB30" | b"XB30"
        );
    let ten_bit = !yuv && format[2] == b'3';

    // Half-float RGB is light, never a signal the renderer scales: always converted.
    if !yuv && wm_buffer::dmabuf::is_half_float(format) {
        return Some(Sampling::Convert);
    }

    match signal_gain(format, color, adjust) {
        Some(gain) if !ten_bit => Some(Sampling::Gain(gain)),
        _ if packed => Some(Sampling::Convert),
        _ => None,
    }
}

fn signal_gain(format: &[u8; 4], color: &ColorDescription, adjust: bool) -> Option<f32> {
    if *color == ColorDescription::default() {
        return Some(1.);
    }

    match format {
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
