use std::{hint::black_box, process::ExitCode, time::Instant};
use stilra_color::*;

/// Pixels in one benchmark row and rows per frame (5120x1440).
const FRAME_WIDTH: usize = 5120;
const FRAME_HEIGHT: usize = 1440;

/// Benchmark repetitions; the reported time is their median.
const TIMING_RUNS: usize = 20;

/// Knuth's multiplicative hash, used to fill frames with mixed pixels.
const PIXEL_HASH: u32 = 2654435761;

fn transform(src: ColorDescription, dst: ColorDescription) -> Transform {
    Transform::new(&src, &dst, Options::default())
}

fn check(ok: bool, name: &str, value: impl std::fmt::Display) -> bool {
    println!("{} {name}  {value}", if ok { "PASS" } else { "FAIL" });
    ok
}

/// Median frame time in milliseconds over `TIMING_RUNS` row-by-row conversions.
fn timed(frame: &[u32], out: &mut [u32], convert: impl Fn(&[u32], &mut [u32])) -> f64 {
    let mut times = [0.; TIMING_RUNS];

    for ms in &mut times {
        let start = Instant::now();

        for (src, dst) in frame
            .as_chunks::<FRAME_WIDTH>()
            .0
            .iter()
            .zip(out.as_chunks_mut::<FRAME_WIDTH>().0)
        {
            convert(black_box(src), dst)
        }

        black_box(&*out);
        *ms = start.elapsed().as_secs_f64() * 1000.;
    }

    times.sort_unstable_by(f64::total_cmp);

    (times[TIMING_RUNS / 2 - 1] + times[TIMING_RUNS / 2]) / 2.
}

/// The color descriptions most checks share.
struct Spaces {
    sdr: ColorDescription,
    pq: ColorDescription,
    linear: ColorDescription,
}

impl Spaces {
    fn new() -> Self {
        let sdr = ColorDescription::default();
        let pq = ColorDescription {
            mastering: None,
            primaries: Primaries::Bt2020,
            transfer: Transfer::Pq,
            luminance: Luminance {
                max: 1000.,
                ..sdr.luminance
            },
        };

        let linear = ColorDescription {
            transfer: Transfer::Linear,
            ..sdr
        };

        Self { sdr, pq, linear }
    }
}

fn check_sdr_white(sdr_to_pq: &Transform) -> bool {
    let white = sdr_to_pq.pixel([1.; 3]);
    let code = (white[0] * 1023.).round();

    check(
        white.iter().all(|v| (v - 0.5807).abs() < 0.0001) && code == 594.,
        "203-nit white",
        format_args!("{:.7} / {code}", white[0]),
    )
}

fn check_pq_round_trip() -> bool {
    let mut ok = true;

    for (nits, signal) in [(0., 0.), (100., 0.5080784), (10000., 1.)] {
        let encoded = pq_encode(nits);
        let decoded = pq_decode(signal);
        ok &= check(
            (encoded - signal).abs() < 0.00001 && (decoded - nits).abs() < 0.01,
            "PQ nits ↔ signal",
            format_args!("{nits} → {encoded:.7}, {signal:.7} → {decoded:.5}"),
        );
    }

    ok
}

fn check_gamut_conversion(spaces: &Spaces) -> bool {
    let wide = ColorDescription {
        primaries: Primaries::Bt2020,
        ..spaces.linear
    };

    let forward = transform(spaces.linear, wide);
    let inverse = transform(wide, spaces.linear);

    let red = forward.pixel([1., 0., 0.]);
    let mut ok = check(
        red.iter()
            .zip([0.6274, 0.0691, 0.0164])
            .all(|(actual, expected)| (actual - expected).abs() < 0.0001),
        "709 red in linear 2020",
        format_args!("{red:.7?}"),
    );

    let mut max_error = 0f32;

    for color in [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.], [0.2, 0.45, 0.8]] {
        let round_trip = inverse.pixel(forward.pixel(color));

        for (actual, expected) in round_trip.into_iter().zip(color) {
            max_error = max_error.max((actual - expected).abs());
        }
    }

    ok &= check(max_error < 1e-5, "709 ↔ 2020 max linear error", max_error);

    ok
}

fn check_dark_codes(spaces: &Spaces) -> bool {
    let piecewise = ColorDescription {
        transfer: Transfer::Srgb,
        ..spaces.sdr
    };

    let dark = [16. / 255.; 3];
    let gamma = transform(spaces.sdr, spaces.linear).pixel(dark)[0];
    let srgb = transform(piecewise, spaces.linear).pixel(dark)[0];

    check(
        (gamma - 0.002263).abs() < 1e-5 && (srgb - 0.005182).abs() < 1e-5,
        "code 16 gamma / sRGB",
        format_args!("{gamma:.7} / {srgb:.7}"),
    )
}

fn check_tone_mapping(spaces: &Spaces) -> bool {
    let hdr = ColorDescription {
        luminance: Luminance {
            max: 4000.,
            ..spaces.pq.luminance
        },
        ..spaces.pq
    };

    let tone = transform(hdr, spaces.pq);
    let knee = 1.5 * pq_encode(1000.) - 0.5 * pq_encode(4000.);
    let slopes = [-0.001, 0.001]
        .map(|step| (tone.pixel([knee + step; 3])[0] - tone.pixel([knee; 3])[0]) / step);
    let peak = pq_decode(tone.pixel([pq_encode(4000.); 3])[0]);

    check(
        (peak - 1000.).abs() < 0.1 && slopes.iter().all(|slope| (slope - 1.).abs() < 0.02),
        "4000 → 1000 nits; knee slopes",
        format_args!("{peak:.3}, {slopes:.5?}"),
    )
}

/// Gray ramp plus an RGB grid with step 5.
fn patch_grid() -> Vec<u32> {
    let mut patches: Vec<u32> = (0..256).map(|i| i * 0x010101).collect();

    for red in (0..256).step_by(5) {
        for green in (0..256).step_by(5) {
            for blue in (0..256).step_by(5) {
                patches.push(red << 16 | green << 8 | blue);
            }
        }
    }

    patches
}

/// Compares every row path against `Transform::pixel` and an SDR round trip.
fn check_row_paths(spaces: &Spaces, sdr_to_pq: &Transform) -> bool {
    let patches = patch_grid();
    let mut fast = vec![0; patches.len()];
    let mut general = fast.clone();
    let mut rgb16 = vec![[0; 3]; patches.len()];
    sdr_to_pq
        .sdr_pq_rows()
        .unwrap()
        .xrgb2101010(&patches, &mut fast);
    let rows = sdr_to_pq.rows();
    rows.xrgb2101010(&patches, &mut general, Input::Xrgb);
    rows.rgb16(&patches, &mut rgb16, Input::Xrgb);

    let pq_with_cll = ColorDescription {
        luminance: Luminance {
            max_cll: Some(203.),
            ..spaces.pq.luminance
        },
        ..spaces.pq
    };

    let back = transform(pq_with_cll, spaces.sdr);

    let mut errors = [0u32; 4];

    for (i, patch) in patches.iter().enumerate() {
        let rgb = [16, 8, 0].map(|shift| ((patch >> shift) & 255) as f32 / 255.);
        let reference = sdr_to_pq.pixel(rgb);
        let result = back.pixel(reference);

        for channel in 0..3 {
            let shift = 20 - channel * 10;
            let code = (reference[channel] * 1023.).round() as u32;
            let channel_errors = [
                code.abs_diff((fast[i] >> shift) & 1023),
                code.abs_diff((general[i] >> shift) & 1023),
                ((reference[channel] * 65535.).round() as u32).abs_diff(rgb16[i][channel] as u32),
                ((result[channel] * 255.).round() as u32)
                    .abs_diff((rgb[channel] * 255.).round() as u32),
            ];

            for (max_error, error) in errors.iter_mut().zip(channel_errors) {
                *max_error = (*max_error).max(error);
            }
        }
    }

    let labels = [
        "SDR fast PQ10",
        "general PQ10",
        "general PQ16",
        "SDR → float PQ → SDR8",
    ];
    let mut ok = true;

    for (label, error) in labels.into_iter().zip(errors) {
        ok &= check(
            error <= 1,
            label,
            format_args!("max error {error} code(s), {} patches", patches.len()),
        );
    }

    ok
}

fn check_linear_blend(spaces: &Spaces) -> bool {
    let blend = transform(spaces.sdr, spaces.sdr);
    let mut out = [[0; 3]; 3];
    blend.rows().rgb16(
        &[0, 0x80808080, 0xffffffff],
        &mut out,
        Input::ArgbOver([0.; 3]),
    );
    let expected = ((128f32 / 255.).powf(1. / 2.2) * 65535.).round() as u16;

    check(
        out[0] == [0; 3]
            && out[1].iter().all(|v| v.abs_diff(expected) <= 1)
            && out[2] == [65535; 3],
        "linear-light white over black",
        format_args!("{:?}", out.map(|pixel| pixel[0])),
    )
}

fn print_frame_times(sdr_to_pq: &Transform) {
    let fast = sdr_to_pq.sdr_pq_rows().unwrap();
    let rows = sdr_to_pq.rows();
    let frame: Vec<_> = (0u32..(FRAME_WIDTH * FRAME_HEIGHT) as u32)
        .map(|i| i.wrapping_mul(PIXEL_HASH))
        .collect();
    let mut out = vec![0; frame.len()];
    let timings = [
        (
            "all-SDR",
            timed(&frame, &mut out, |src, dst| fast.xrgb2101010(src, dst)),
        ),
        (
            "general",
            timed(&frame, &mut out, |src, dst| {
                rows.xrgb2101010(src, dst, Input::Xrgb)
            }),
        ),
    ];

    for (label, ms) in timings {
        println!("{label} {FRAME_WIDTH}x{FRAME_HEIGHT} median of {TIMING_RUNS}: {ms:.3} ms");
    }
}

fn main() -> ExitCode {
    let spaces = Spaces::new();
    let sdr_to_pq = transform(spaces.sdr, spaces.pq);

    let mut ok = check_sdr_white(&sdr_to_pq);
    ok &= check_pq_round_trip();
    ok &= check_gamut_conversion(&spaces);
    ok &= check_dark_codes(&spaces);
    ok &= check_tone_mapping(&spaces);
    ok &= check_row_paths(&spaces, &sdr_to_pq);
    ok &= check_linear_blend(&spaces);
    print_frame_times(&sdr_to_pq);

    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
