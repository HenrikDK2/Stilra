//! Row conversion from native HDR pixels to the SDR shadow.
use crate::{
    render::animated::Placement,
    state::{State, Surface},
};
use stilra_color::{ColorDescription, Options, Rows, Transfer, Transform};

pub(crate) use wm_commit_model::hdr_image::sdr_description;

/// Wider-gamut, PQ, HLG or extended-range content: it takes the HDR light pass. SDR-range
/// content (sRGB primaries, sRGB or gamma 2.2 transfer, nothing above SDR white) keeps its
/// SDR shadow, converted as in SDR mode, and composes and blends in the SDR scene.
pub(crate) fn hdr_content(source: &ColorDescription) -> bool {
    let gamma = matches!(source.transfer, Transfer::Srgb | Transfer::Gamma22);
    let sdr = ColorDescription {
        transfer: Transfer::Gamma22,
        ..*source
    };

    !(gamma && sdr.is_sdr_passthrough())
}

/// Owning output id for `surface`: largest canvas overlap while placed, else last known output.
fn primary_output(state: &State, surface: &Surface) -> Option<u32> {
    if let Some(place) = Placement::of(surface) {
        let rect = place.image.clip(place.content);
        let mut primary = None;
        let mut largest = 0;

        for output in &state.outputs {
            let overlap = rect.clip(output.canvas);
            if overlap.is_empty() {
                continue;
            }

            let area = i64::from(overlap.w) * i64::from(overlap.h);
            if area > largest {
                largest = area;
                primary = Some(output.id);
            }
        }

        if primary.is_some() {
            return primary;
        }
    }

    surface.output.or(surface.last_output)
}

/// Destination SDR reference white in cd/m² for `surface`'s SDR shadow.
pub(crate) fn shadow_white(state: &State, surface: &Surface) -> f32 {
    if let Some(color) = state.views.color_of(
        primary_output(state, surface),
        state.render.output_color.as_deref(),
    ) {
        return sdr_description(color.luminance.reference_white)
            .luminance
            .reference_white;
    }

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
                .or(surface.last_output)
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
