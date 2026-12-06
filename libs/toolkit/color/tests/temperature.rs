use stilra_color::{
    ColorDescription, NEUTRAL_KELVIN, Options, Primaries, Transfer, Transform, pq_decode, pq_encode,
};

fn pq_output() -> ColorDescription {
    ColorDescription {
        primaries: Primaries::Bt2020,
        transfer: Transfer::Pq,
        ..ColorDescription::default()
    }
}

#[test]
fn pq_clamps_black_white_and_out_of_range_values() {
    const PEAK_NITS: f32 = 10_000.;
    assert_eq!(pq_encode(f32::NEG_INFINITY), 0.);
    assert_eq!(pq_encode(0.), 0.);
    assert_eq!(pq_encode(PEAK_NITS), 1.);
    assert_eq!(pq_encode(f32::INFINITY), 1.);
    assert_eq!(pq_decode(f32::NEG_INFINITY), 0.);
    assert_eq!(pq_decode(0.), 0.);
    assert_eq!(pq_decode(1.), PEAK_NITS);
    assert_eq!(pq_decode(f32::INFINITY), PEAK_NITS);
}

fn white_nits(kelvin: Option<f32>) -> [f32; 3] {
    let options = Options {
        temperature: kelvin,
        ..Options::default()
    };

    Transform::new(&ColorDescription::default(), &pq_output(), options)
        .pixel([1.; 3])
        .map(pq_decode)
}

#[test]
fn neutral_temperature_changes_nothing() {
    assert_eq!(white_nits(Some(NEUTRAL_KELVIN)), white_nits(None));
}

#[test]
fn warm_temperature_only_dims_blue_and_green() {
    let neutral = white_nits(None);
    let warm = white_nits(Some(3400.));

    assert!(
        (warm[0] - neutral[0]).abs() < 0.5,
        "red keeps full white: {warm:?}"
    );
    assert!(warm[1] < neutral[1] * 0.95 && warm[2] < warm[1], "{warm:?}");
    assert!(warm[2] < neutral[2] * 0.6, "{warm:?}");

    // Colder values keep warming.
    let warmer = white_nits(Some(2000.));
    assert!(warmer[1] < warm[1] && warmer[2] < warm[2], "{warmer:?}");
}
