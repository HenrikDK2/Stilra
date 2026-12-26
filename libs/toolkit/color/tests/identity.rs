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

/// Whether only the destination range can change the signal.
fn shader_only_limits_range(transform: &Transform) -> bool {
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
fn the_output_description_still_caps_codes_at_its_peak() {
    let pq = stilra_color::pq_encode;
    let transform = surface(&output(), Options::default());
    assert!(!transform.is_identity());
    assert!(shader_only_limits_range(&transform));
    for (input, expected) in [(400., 400.), (1000., 1000.), (4000., 1000.)] {
        assert!((transform.pixel([pq(input); 3])[0] - pq(expected)).abs() < 0.0001);
    }
}

#[test]
fn pq_content_within_the_output_peak_passes_whatever_its_luminance_fields_say() {
    let mut source = output();
    source.luminance.reference_white = 100.;
    source.luminance.min = 0.;
    let limits_only =
        |source: &ColorDescription| shader_only_limits_range(&surface(source, Options::default()));
    assert!(limits_only(&source), "reference white and black level");

    source.luminance.max = 400.;
    source.luminance.max_cll = Some(350.);
    source.luminance.max_fall = Some(120.);
    assert!(limits_only(&source), "content light levels below the peak");

    source.mastering = Some(MasteringDisplay {
        primaries: Primaries::Bt2020,
        min: 0.001,
        max: 1000.,
    });
    assert!(limits_only(&source), "mastering display at the output peak");
    let transform = surface(&source, Options::default());
    assert!(
        !transform.is_identity(),
        "metadata cannot constrain the codes"
    );
    let signal = stilra_color::pq_encode(350.);
    assert!((transform.pixel([signal; 3])[0] - signal).abs() < 0.0001);
}

#[test]
fn pq_without_metadata_counts_as_one_thousand_nits() {
    let source = pq(Primaries::Bt2020, 10_000.);
    assert!(shader_only_limits_range(&surface(
        &source,
        Options::default()
    )));
    assert!(!identity(&source));
    let mut output = output();
    output.luminance.max = 600.;
    let transform =
        Transform::from_surface(&pq(Primaries::Bt2020, 10_000.), &output, Options::default());
    assert!(!transform.is_identity());
    assert!(!shader_only_limits_range(&transform));
}

#[test]
fn content_brighter_than_the_output_needs_tone_mapping() {
    let mut source = output();
    source.luminance.max_cll = Some(4000.);
    assert!(
        !shader_only_limits_range(&surface(&source, Options::default())),
        "max_cll above the peak"
    );

    let mut source = output();
    source.mastering = Some(MasteringDisplay {
        primaries: Primaries::Bt2020,
        min: 0.,
        max: 4000.,
    });
    let transform = surface(&source, Options::default());
    assert!(!transform.is_identity(), "mastering above the peak");
    assert!(!shader_only_limits_range(&transform));

    let declared = pq(Primaries::Bt2020, 4000.);
    assert!(!shader_only_limits_range(&surface(
        &declared,
        Options::default()
    )));
}

#[test]
fn other_primaries_or_transfers_are_never_the_identity() {
    let full = pq(Primaries::Bt2020, 10_000.);
    let identity = |source: &ColorDescription| {
        Transform::from_surface(source, &full, Options::default()).is_identity()
    };
    assert!(identity(&full));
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
    let source = pq(Primaries::Bt2020, 10_000.);
    let transform = |options| Transform::from_surface(&source, &source, options);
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
        assert!(!transform(options).is_identity(), "{options:?}");
    }

    // Vividness and the native panel gamut reshape SDR sRGB only.
    let native = Options {
        native: Some([[0.68, 0.32], [0.265, 0.69], [0.15, 0.06], [0.3127, 0.329]]),
        ..Options::default()
    };
    assert!(transform(native).is_identity());
    let vivid = Options {
        vividness: 1.,
        ..Options::default()
    };
    assert!(transform(vivid).is_identity());
}

#[test]
fn identity_keeps_every_pq_code() {
    let full = pq(Primaries::Bt2020, 10_000.);
    let transform = Transform::from_surface(&output(), &full, Options::default());
    assert!(transform.is_identity());

    for step in 0..=1023_u16 {
        let code = f32::from(step) / 1023.;
        assert_eq!(
            transform.pixel([code, code * 0.5, 1. - code]),
            [code, code * 0.5, 1. - code]
        );
    }
}

#[test]
fn scrgb_preserves_highlights_and_sdr_signals_remain_bounded() {
    let mut source = output();
    source.transfer = Transfer::Linear;
    source.luminance.reference_white = 80.;
    let transform = Transform::new(&source, &output(), Options::default());
    for signal in [0., 1., 4., 12.5] {
        let expected = stilra_color::pq_encode(signal * 80.);
        for actual in transform.pixel([signal; 3]) {
            assert!((actual - expected).abs() < 0.0001, "{signal} -> {actual}");
        }
    }

    let sdr = surface(&ColorDescription::default(), Options::default());
    assert_eq!(sdr.pixel([1.; 3]), sdr.pixel([4.; 3]));
}

#[test]
fn reference_white_knee_and_premultiplied_blend() {
    use stilra_color::{Input, pq_decode, pq_encode};
    let sdr = ColorDescription::default();
    let white = Transform::new(&sdr, &output(), Options::default()).pixel([1.; 3]);
    assert!(
        white
            .iter()
            .all(|v| (v - 0.5807).abs() < 0.0001 && (v * 1023.).round() == 594.)
    );
    for (nits, signal) in [(0., 0.), (100., 0.5080784), (10000., 1.)] {
        assert!((pq_encode(nits) - signal).abs() < 0.00001);
        assert!((pq_decode(signal) - nits).abs() < 0.01);
    }

    let mut hdr = output();
    hdr.luminance.max_cll = Some(4000.);
    hdr.luminance.min = 0.;
    let mut dst = output();
    dst.luminance.min = 0.;
    let tone = Transform::new(&hdr, &dst, Options::default());
    let knee = 1.5 * pq_encode(1000.) - 0.5 * pq_encode(4000.);
    for step in [-0.001, 0.001] {
        let slope = (tone.pixel([knee + step; 3])[0] - tone.pixel([knee; 3])[0]) / step;
        assert!((slope - 1.).abs() < 0.02);
    }

    assert!((pq_decode(tone.pixel([pq_encode(4000.); 3])[0]) - 1000.).abs() < 0.1);
    let mut out = [[0; 3]; 3];
    Transform::new(&sdr, &sdr, Options::default()).rows().rgb16(
        &[0, 0x80808080, 0xffffffff],
        &mut out,
        Input::ArgbOver([0.; 3]),
    );
    let expected = ((128f32 / 255.).powf(1. / 2.2) * 65535.).round() as u16;
    assert_eq!(out[0], [0; 3]);
    assert!(out[1].iter().all(|v| v.abs_diff(expected) <= 1));
    assert_eq!(out[2], [65535; 3]);
}

#[test]
fn flat_mixed_and_tail_codes_agree() {
    use stilra_color::Input;
    let mut source = output();
    source.luminance.max_cll = Some(4000.);
    let transform = surface(&source, Options::default());
    let reference = transform.rows10();
    let accelerated = transform
        .rows10()
        .with_kernel(stilra_sys_pixels::color_hdr::hdr);
    for base in (0..1024).step_by(128) {
        let pixels = std::array::from_fn::<_, 257, _>(|i| {
            let code = base + if i < 128 { 0 } else { (i % 128) as u32 };
            code * 0x00100401
        });
        let mut scalar = [0; 257];
        let mut vector = [0; 257];
        reference.xrgb2101010(&pixels, &mut scalar, Input::Xrgb);
        accelerated.xrgb2101010(&pixels, &mut vector, Input::Xrgb);
        for (i, (a, b)) in scalar.iter().zip(vector).enumerate() {
            assert_eq!(*a, b, "code block {base} at {i}");
        }
    }
}
