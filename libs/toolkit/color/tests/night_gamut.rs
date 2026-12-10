//! Night light on an HDR output tints SDR content as the panel's SDR mode shows it.

use stilra_color::{ColorDescription, Options, Primaries, Transfer, Transform};

const KELVIN: f32 = 4200.;
/// Wide-gamut panel (Display P3 chromaticities), red, green, blue, white.
const PANEL: [[f32; 2]; 4] = [
    [0.680, 0.320],
    [0.265, 0.690],
    [0.150, 0.060],
    [0.3127, 0.3290],
];
const COLORS: [[f32; 3]; 3] = [[0.5; 3], [0.86; 3], [0.12, 0.55, 0.82]];

fn linear(primaries: Primaries) -> ColorDescription {
    ColorDescription {
        primaries,
        transfer: Transfer::Linear,
        ..ColorDescription::default()
    }
}

fn close(got: [f32; 3], want: [f32; 3], what: &str) {
    assert!(
        got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-3),
        "{what}: {got:?} vs {want:?}"
    );
}

#[test]
fn native_gamut_night_light_matches_sdr_mode_on_the_panel() {
    let srgb = ColorDescription::default();
    let night = Options {
        temperature: Some(KELVIN),
        ..Options::default()
    };

    // SDR mode: the SDR stage shifts sRGB codes; the panel shows them on its primaries.
    let sdr_stage = Transform::new(&srgb, &srgb, night);
    let panel = Options {
        native: Some(PANEL),
        ..Options::default()
    };

    let shown = Transform::new(&srgb, &linear(Primaries::Bt2020), panel);
    let hdr = Transform::new(
        &srgb,
        &linear(Primaries::Bt2020),
        Options {
            native: Some(PANEL),
            ..night
        },
    );

    for color in COLORS {
        close(
            hdr.pixel(color),
            shown.pixel(sdr_stage.pixel(color)),
            "native",
        );
    }
}

#[test]
fn icc_night_light_on_hdr_matches_the_sdr_stage() {
    let srgb = ColorDescription::default();
    let night = Options {
        temperature: Some(KELVIN),
        ..Options::default()
    };

    // The SDR stage converts to the profile primaries and shifts in them.
    let sdr_stage = Transform::new(&srgb, &linear(Primaries::DisplayP3), night);
    let hdr = Transform::new(
        &srgb,
        &linear(Primaries::Bt2020),
        Options {
            display: Some(Primaries::DisplayP3),
            ..night
        },
    );

    for color in COLORS {
        close(hdr.pixel(color), sdr_stage.pixel(color), "icc");
    }
}
