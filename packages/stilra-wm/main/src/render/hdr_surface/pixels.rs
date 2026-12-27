//! Row conversion from native HDR pixels to the SDR shadow.
use crate::render::animated::Placement;
use crate::state::{State, Surface};
use stilra_color::{ColorDescription, Options, Rows, Transform};

/// Default SDR description anchored to `white` cd/m², clamped defensively.
pub(crate) fn sdr_description(white: f32) -> ColorDescription {
    let default = ColorDescription::default();
    let white = if white.is_finite() {
        white.clamp(1., 10_000.)
    } else {
        default.luminance.reference_white
    };

    default.with_reference_white(white)
}

/// Destination SDR reference white in cd/m² for `surface`'s SDR shadow.
pub(crate) fn shadow_white(state: &State, surface: &Surface) -> f32 {
    let default = ColorDescription::default().luminance.reference_white;
    let Some(output) = &state.render.output_color else {
        return default;
    };

    let white = if !state.mixed_hdr() {
        output.description.luminance.reference_white
    } else {
        let on_hdr = if let Some(place) = Placement::of(surface) {
            let rect = place.image.clip(place.content);
            state
                .outputs
                .iter()
                .any(|o| o.hdr && !rect.clip(o.canvas).is_empty())
        } else {
            surface
                .output
                .is_some_and(|id| state.outputs.iter().any(|o| o.id == id && o.hdr))
        };

        if on_hdr {
            output.description.luminance.reference_white
        } else {
            default
        }
    };

    sdr_description(white).luminance.reference_white
}

pub(super) fn sdr_rows(source: &ColorDescription, ten_bit: bool, white: f32) -> Rows {
    let dst = sdr_description(white);
    let transfer = Transform::from_surface(source, &dst, Options::default());
    if ten_bit {
        transfer.rows10()
    } else {
        transfer.rows()
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
