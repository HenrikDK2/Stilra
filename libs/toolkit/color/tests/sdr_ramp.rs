//! SDR content on a PQ output keeps its SDR-mode luminance: nits = white * code^2.2.
use stilra_color::{
    ColorDescription, Luminance, Options, Primaries, Transfer, Transform, pq_decode, pq_encode,
};

const WHITES: [f32; 3] = [203., 300., 400.];

/// The owner's panel: peak 1015, minimum 0.05.
const PEAK: f32 = 1015.;
const MIN: f32 = 0.05;

fn sdr(white: f32) -> ColorDescription {
    let mut sdr = ColorDescription::default();
    sdr.luminance.reference_white = white;
    sdr.luminance.max = white;

    sdr
}

fn output(white: f32, peak: f32, min: f32) -> ColorDescription {
    ColorDescription {
        primaries: Primaries::Bt2020,
        transfer: Transfer::Pq,
        luminance: Luminance {
            reference_white: white,
            max: peak,
            min,
            ..sdr(white).luminance
        },
        mastering: None,
    }
}

/// The composed-frame conversion, as `render::output_color::sdr_transform` builds it.
fn frame(white: f32) -> Transform {
    Transform::new(&sdr(white), &output(white, 10000., 0.), Options::default())
}

/// An untagged surface on the real output, as `surface_transform` builds it.
fn surface(white: f32) -> Transform {
    Transform::from_surface(
        &ColorDescription::default(),
        &output(white, PEAK, MIN),
        Options::default(),
    )
}

fn expected_code(white: f32, code: u32) -> f32 {
    let nits = white * (code as f32 / 255.).powf(2.2);

    pq_encode(nits) * 1023.
}

fn assert_ramp(codes: impl Fn(u32) -> f32, white: f32) {
    for code in 0..=255 {
        let got = codes(code);
        let want = expected_code(white, code);

        assert!(
            (got - want).abs() <= 1.,
            "white {white} code {code}: PQ code {got} vs {want}"
        );
    }

    assert_eq!(codes(0).round(), 0., "code 0 stays 0 nits");
}

#[test]
fn gpu_equivalent_gray_ramp_is_white_times_code_pow_2_2() {
    for white in WHITES {
        for transform in [frame(white), surface(white)] {
            assert!(transform.shader().tone[1] == 0., "SDR is never tone-mapped");

            assert_ramp(
                |code| {
                    let v = code as f32 / 255.;

                    transform.pixel([v; 3])[1] * 1023.
                },
                white,
            );
        }
    }
}

#[test]
fn sdr_white_below_peak_is_not_tone_compressed() {
    for white in WHITES {
        let white_code = surface(white).pixel([1.; 3])[0];

        assert!((pq_decode(white_code) - white).abs() < white * 0.003);
    }
}

#[test]
fn cpu_rows_gray_ramp_is_white_times_code_pow_2_2() {
    for white in WHITES {
        let rows = frame(white)
            .sdr_pq_rows()
            .unwrap()
            .with_kernel(stilra_sys::color::sdr);
        let src: Vec<u32> = (0..=255u32)
            .map(|c| 0xff00_0000 | (c * 0x0001_0101))
            .collect();
        let mut out = vec![0; 256];
        rows.xrgb2101010(&src, &mut out);

        assert_ramp(|code| (out[code as usize] & 1023) as f32, white);
    }
}
