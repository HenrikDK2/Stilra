//! `Transform::is_identity` for surface content: when it holds, the transform
//! changes no signal, so a buffer in the output's PQ signal may reach the
//! display untouched (direct scanout). Each case also checks the shader
//! parameters of a transform that is not the identity.

use stilra_color::Transform;
use stilra_color::{ColorDescription, Luminance, MasteringDisplay, Options, Primaries, Transfer};

fn pq(primaries: Primaries, peak: f32) -> ColorDescription {
    ColorDescription {
        primaries,
        transfer: Transfer::Pq,
        luminance: Luminance {
            reference_white: 203.,
            min: 0.005,
            max: peak,
            max_cll: None,
            max_fall: None,
        },
        mastering: None,
    }
}

fn output() -> ColorDescription {
    pq(Primaries::Bt2020, 1000.)
}

fn surface(source: &ColorDescription, options: Options) -> Transform {
    Transform::from_surface(source, &output(), options)
}

fn identity(source: &ColorDescription) -> bool {
    surface(source, Options::default()).is_identity()
}

/// Whether the shader leaves every channel alone: identity matrix, no tone map,
/// equal transfers.
fn shader_is_neutral(transform: &Transform) -> bool {
    let params = transform.shader();
    let one = |row: usize, column: usize| (params.rows[row][column] - 1.).abs() < 1e-6;
    let zero = |row: usize, column: usize| params.rows[row][column].abs() < 1e-6;

    (0..3).all(|row| {
        (0..3).all(|column| {
            if row == column {
                one(row, column)
            } else {
                zero(row, column)
            }
        })
    }) && params.tone == [0.; 4]
        && params.src_tf == params.dst_tf
}

#[test]
fn the_output_description_itself_is_the_identity() {
    let transform = surface(&output(), Options::default());
    assert!(transform.is_identity());
    assert!(shader_is_neutral(&transform));
}

#[test]
fn pq_content_within_the_output_peak_passes_whatever_its_luminance_fields_say() {
    let mut source = output();
    source.luminance.reference_white = 100.;
    source.luminance.min = 0.;
    assert!(identity(&source), "reference white and black level");

    source.luminance.max = 400.;
    source.luminance.max_cll = Some(350.);
    source.luminance.max_fall = Some(120.);
    assert!(identity(&source), "content light levels below the peak");

    source.mastering = Some(MasteringDisplay {
        primaries: Primaries::Bt2020,
        min: 0.001,
        max: 1000.,
    });
    assert!(identity(&source), "mastering display at the output peak");
    assert!(shader_is_neutral(&surface(&source, Options::default())));
}

#[test]
fn pq_without_metadata_counts_as_one_thousand_nits() {
    assert!(identity(&pq(Primaries::Bt2020, 10_000.)));
    let mut output = output();
    output.luminance.max = 600.;
    let transform =
        Transform::from_surface(&pq(Primaries::Bt2020, 10_000.), &output, Options::default());
    assert!(!transform.is_identity());
    assert!(!shader_is_neutral(&transform));
}

#[test]
fn content_brighter_than_the_output_needs_tone_mapping() {
    let mut source = output();
    source.luminance.max_cll = Some(4000.);
    assert!(!identity(&source), "max_cll above the peak");

    let mut source = output();
    source.mastering = Some(MasteringDisplay {
        primaries: Primaries::Bt2020,
        min: 0.,
        max: 4000.,
    });
    let transform = surface(&source, Options::default());
    assert!(!transform.is_identity(), "mastering above the peak");
    assert!(!shader_is_neutral(&transform));
}

#[test]
fn other_primaries_or_transfers_are_never_the_identity() {
    assert!(!identity(&pq(Primaries::DisplayP3, 1000.)));
    assert!(!identity(&pq(Primaries::Srgb, 1000.)));

    for transfer in [
        Transfer::Hlg,
        Transfer::Gamma22,
        Transfer::Srgb,
        Transfer::Linear,
    ] {
        let mut source = output();
        source.transfer = transfer;
        assert!(!identity(&source), "{transfer:?}");
    }

    assert!(!identity(&ColorDescription::default()));
}

#[test]
fn output_tuning_breaks_the_identity() {
    let source = output();
    let tuned = [
        Options {
            temperature: Some(4200.),
            ..Options::default()
        },
        Options {
            display: Some(Primaries::DisplayP3),
            ..Options::default()
        },
    ];

    for options in tuned {
        assert!(!surface(&source, options).is_identity(), "{options:?}");
    }

    // Vividness and the native panel gamut reshape SDR sRGB only.
    let native = Options {
        native: Some([[0.68, 0.32], [0.265, 0.69], [0.15, 0.06], [0.3127, 0.329]]),
        ..Options::default()
    };
    assert!(surface(&source, native).is_identity());
    let vivid = Options {
        vividness: 1.,
        ..Options::default()
    };
    assert!(surface(&source, vivid).is_identity());
}

#[test]
fn identity_keeps_every_pq_code() {
    let transform = surface(&output(), Options::default());

    for step in 0..=1023_u16 {
        let code = f32::from(step) / 1023.;
        assert_eq!(
            transform.pixel([code, code * 0.5, 1. - code]),
            [code, code * 0.5, 1. - code]
        );
    }
}
