use stilra_color::{
    ColorDescription, Input, Luminance, MasteringDisplay, Options, Primaries, Rows, Transfer,
    Transform,
};

fn pq(peak: f32) -> ColorDescription {
    let sdr = ColorDescription::default();
    ColorDescription {
        primaries: Primaries::Bt2020,
        transfer: Transfer::Pq,
        luminance: Luminance {
            max: peak,
            ..sdr.luminance
        },
        ..sdr
    }
}

fn channels(pixel: u32) -> [u32; 3] {
    [20, 10, 0].map(|shift| (pixel >> shift) & 1023u32)
}

fn hdr() -> ColorDescription {
    ColorDescription {
        mastering: Some(MasteringDisplay {
            primaries: Primaries::DisplayP3,
            min: 0.,
            max: 1000.,
        }),
        ..pq(4000.)
    }
}

/// Opaque SDR patches: black, white and red.
const SDR_PATCHES: [u32; 3] = [0xff000000, 0xffffffff, 0xffff0000];

/// PQ10 codes of `SDR_PATCHES` on a 600-nit PQ output.
const SDR_PATCH_CODES: [[u32; 3]; 3] = [[0; 3], [594; 3], [545, 335, 225]];

/// Backdrop in destination-linear nits used for ARGB-over checks.
const BACKDROP_NITS: [f32; 3] = [0., 50., 600.];

/// Knuth's multiplicative hashes, used to fill rows with mixed pixels.
const PIXEL_HASH: u32 = 2654435761;
const BACKDROP_HASH: u32 = 2246822519;

/// Benchmark frame size (5120x1440).
const FRAME_WIDTH: usize = 5120;
const FRAME_HEIGHT: usize = 1440;

/// Frame benchmark repetitions; the reported time is their median.
const FRAME_RUNS: usize = 5;

fn sdr_to_pq() -> Transform {
    Transform::new(&ColorDescription::default(), &pq(600.), Options::default())
}

fn hdr_to_pq() -> Transform {
    Transform::new(&hdr(), &pq(600.), Options::default())
}

/// Hashed pixels with a flat opaque span, a flat translucent span and one odd pixel inside it.
fn mixed_pixels() -> Vec<u32> {
    let mut pixels: Vec<_> = (0u32..8193).map(|i| i.wrapping_mul(PIXEL_HASH)).collect();
    pixels[0..256].fill(0xff224466);
    pixels[512..896].fill(0x80204060);
    pixels[710] ^= 1;

    pixels
}

/// Every channel of each pixel pair differs by at most one code.
fn within_one_code(lhs: &[u32], rhs: &[u32]) -> bool {
    lhs.iter().zip(rhs).all(|(&left, &right)| {
        channels(left)
            .into_iter()
            .zip(channels(right))
            .all(|(x, y)| x.abs_diff(y) <= 1)
    })
}

#[test]
fn sdr_pq_rows_match_reference_codes_and_kernel() {
    let transform = sdr_to_pq();
    let mut out = [0; 3];
    transform
        .sdr_pq_rows()
        .unwrap()
        .with_kernel(stilra_sys::color::sdr)
        .xrgb2101010(&SDR_PATCHES, &mut out);
    assert_eq!(out.map(channels), SDR_PATCH_CODES);

    let pixels = mixed_pixels();
    let mut scalar = vec![0; pixels.len()];
    let mut simd = scalar.clone();
    transform
        .sdr_pq_rows()
        .unwrap()
        .xrgb2101010(&pixels, &mut scalar);
    transform
        .sdr_pq_rows()
        .unwrap()
        .with_kernel(stilra_sys::color::sdr)
        .xrgb2101010(&pixels, &mut simd);
    assert_eq!(scalar, simd);

    let single = transform.sdr_pq_rows().unwrap();

    for (pixel, value) in pixels.iter().zip(&simd) {
        let mut expected = [0];
        single.xrgb2101010(std::slice::from_ref(pixel), &mut expected);
        assert_eq!(*value, expected[0]);
    }
}

#[test]
fn general_rows_blend_argb_in_linear_light() {
    let rows = sdr_to_pq().rows();
    let mut out = [0; 3];
    rows.xrgb2101010(&SDR_PATCHES, &mut out, Input::ArgbOver([0.; 3]));
    assert_eq!(out.map(channels), SDR_PATCH_CODES);

    rows.xrgb2101010(&[0x80808080], &mut out[..1], Input::ArgbOver([0.; 3]));
    assert_eq!(channels(out[0]), [522; 3]);
}

#[test]
fn tone_mapping_rolls_off_monotonically_to_peak() {
    let ramp: [u32; 256] = std::array::from_fn(|i| (i as u32) * 0x010101);
    let mut codes = [0; 256];
    hdr_to_pq()
        .rows()
        .xrgb2101010(&ramp, &mut codes, Input::Xrgb);
    assert!(codes.windows(2).all(|pair| pair[0] <= pair[1]));

    // An 8-bit PQ code of 192 is just above 1000 nits.
    assert_eq!(channels(codes[192]), [712; 3]);
    assert_eq!(channels(codes[255]), [712; 3]);
    assert!(channels(codes[180])[0] < 712 && channels(codes[180])[0] > 685);
}

#[test]
fn hdr_kernel_matches_scalar_rows() {
    let tone = hdr_to_pq();
    let pixels = mixed_pixels();
    let mut scalar = vec![0; pixels.len()];
    let mut simd = scalar.clone();
    let fast = tone.rows().with_kernel(stilra_sys::color_hdr::hdr);
    let reference = tone.rows();

    for input in [Input::Xrgb, Input::ArgbOver(BACKDROP_NITS)] {
        fast.xrgb2101010(&pixels, &mut simd, input);
        reference.xrgb2101010(&pixels, &mut scalar, input);

        for (&a, &b) in simd.iter().zip(&scalar) {
            assert!(within_one_code(&[a], &[b]), "{a:x} {b:x}");
        }
    }
}

#[test]
fn over_row_matches_per_pixel_backdrop_blend() {
    let tone = hdr_to_pq();
    let pixels = mixed_pixels();
    let backdrop: Vec<_> = (0..pixels.len())
        .map(|i| (i as u32).wrapping_mul(BACKDROP_HASH))
        .collect();
    let mut scalar = vec![0; pixels.len()];
    let mut simd = scalar.clone();

    for reference in [tone.rows(), tone.rows10()] {
        for ((pixel, back), out) in pixels.iter().zip(&backdrop).zip(&mut scalar) {
            reference.xrgb2101010(
                std::slice::from_ref(pixel),
                std::slice::from_mut(out),
                Input::ArgbOver(reference.backdrop(*back)),
            );
        }

        let fast =
            reference.with_kernels(stilra_sys::color_hdr::hdr, stilra_sys::color_hdr::hdr_over);

        for external in [true, false] {
            if external {
                simd.fill(0);
            } else {
                simd.copy_from_slice(&backdrop);
            }

            fast.over_row(&pixels, &mut simd, external.then_some(&backdrop[..]));
            assert!(within_one_code(&simd, &scalar));
        }
    }
}

/// Each converted pixel matches straight decode, `Transform::pixel` and a linear-light blend.
fn assert_rows10_match_transform(rows: &Rows, tone: &Transform, pixels: &[u32], input: Input) {
    let mut out = vec![0; pixels.len()];
    rows.xrgb2101010(pixels, &mut out, input);

    for (&pixel, &converted) in pixels.iter().zip(&out) {
        let opacity = match input {
            Input::Xrgb => 1.,
            Input::ArgbOver(_) => (pixel >> 30) as f32 / 3.,
        };

        let signal = channels(pixel)
            .map(|code| (code as f32 / 1023. / opacity.max(f32::MIN_POSITIVE)).min(1.));
        let mapped = tone.pixel(signal);

        for (i, code) in channels(converted).into_iter().enumerate() {
            let light =
                opacity * stilra_color::pq_decode(mapped[i]) + (1. - opacity) * BACKDROP_NITS[i];
            let expected = (stilra_color::pq_encode(light) * 1023.).round() as u32;
            assert!(code.abs_diff(expected) <= 1, "{pixel:x} {code} {expected}");
        }
    }
}

#[test]
fn rows10_match_transform_pixel() {
    let tone = hdr_to_pq();
    let pixels = mixed_pixels();

    for rows in [
        tone.rows10(),
        tone.rows10().with_kernel(stilra_sys::color_hdr::hdr),
    ] {
        for input in [Input::Xrgb, Input::ArgbOver(BACKDROP_NITS)] {
            assert_rows10_match_transform(&rows, &tone, &pixels, input);
        }
    }
}

#[test]
fn identity_transform_passes_signal_through() {
    let source = hdr();
    let identity = Transform::new(&source, &source, Options::default());
    let signal = [0.101234, 0.423456, 0.745678];
    assert!(identity.is_identity());
    assert_eq!(identity.pixel(signal), signal);
}

/// Prints the median per-pixel and per-frame time of converting `frame` row by row.
fn measure_frame(
    out: &mut [u32],
    label: &str,
    frame: &[u32],
    convert: &dyn Fn(&[u32], &mut [u32]),
) {
    use std::{hint::black_box, time::Instant};

    let mut times = [0.; FRAME_RUNS];

    for ms in &mut times {
        let start = Instant::now();

        for (src, dst) in frame
            .as_chunks::<FRAME_WIDTH>()
            .0
            .iter()
            .zip(out.as_chunks_mut::<FRAME_WIDTH>().0)
        {
            convert(black_box(src), dst);
        }

        black_box(&*out);
        *ms = start.elapsed().as_secs_f64() * 1000.;
    }

    times.sort_by(f64::total_cmp);
    let ms = times[FRAME_RUNS / 2];
    println!(
        "{label}: {:.2} ns/pixel, {ms:.2} ms/frame",
        ms * 1e6 / frame.len() as f64
    );
}

#[test]
#[ignore = "release-mode frame benchmark"]
fn frame_cost() {
    let compact = sdr_to_pq()
        .sdr_pq_rows()
        .unwrap()
        .with_kernel(stilra_sys::color::sdr);
    let tone = hdr_to_pq();
    let rows = tone.rows().with_kernel(stilra_sys::color_hdr::hdr);
    let mut frame: Vec<_> = (0u32..(FRAME_WIDTH * FRAME_HEIGHT) as u32)
        .map(|i| i.wrapping_mul(PIXEL_HASH))
        .collect();
    let mut out = vec![0; frame.len()];
    let mut check = [0; 3];
    compact.xrgb2101010(&SDR_PATCHES, &mut check);
    assert_eq!(check.map(channels), SDR_PATCH_CODES);

    measure_frame(&mut out, "SDR factored LUT", &frame, &|s, d| {
        compact.xrgb2101010(s, d)
    });
    measure_frame(&mut out, "HDR tone map", &frame, &|s, d| {
        rows.xrgb2101010(s, d, Input::Xrgb)
    });
    let ten = tone.rows10().with_kernel(stilra_sys::color_hdr::hdr);
    measure_frame(&mut out, "HDR10 tone map", &frame, &|s, d| {
        ten.xrgb2101010(s, d, Input::Xrgb)
    });
    let alpha = Input::ArgbOver(BACKDROP_NITS);
    measure_frame(&mut out, "HDR10 ARGB-over", &frame, &|s, d| {
        ten.xrgb2101010(s, d, alpha)
    });

    for pixel in &mut frame {
        // Premultiply the hashed color by its alpha.
        let alpha = *pixel >> 24;
        let [red, green, blue] = [16, 8, 0].map(|shift| ((*pixel >> shift) & 255u32) * alpha / 255);
        *pixel = (alpha << 24) | (red << 16) | (green << 8) | blue;
    }

    let backdrop: Vec<_> = (0u32..FRAME_WIDTH as u32)
        .map(|i| i.wrapping_mul(BACKDROP_HASH))
        .collect();
    let dense = tone
        .rows()
        .with_kernels(stilra_sys::color_hdr::hdr, stilra_sys::color_hdr::hdr_over);
    measure_frame(&mut out, "HDR ARGB-over dense backdrop", &frame, &|s, d| {
        dense.over_row(s, d, Some(&backdrop))
    });
    let scalar = tone.rows();
    measure_frame(&mut out, "HDR ARGB-over scalar", &frame, &|s, d| {
        scalar.xrgb2101010(s, d, alpha)
    });
    measure_frame(&mut out, "HDR ARGB-over", &frame, &|s, d| {
        rows.xrgb2101010(s, d, alpha)
    });

    for (i, row) in frame.chunks_mut(FRAME_WIDTH).enumerate() {
        row.fill(0x80402000 | (i as u32 & 127));
    }

    measure_frame(&mut out, "SDR flat rows", &frame, &|s, d| {
        compact.xrgb2101010(s, d)
    });
    measure_frame(&mut out, "HDR ARGB-over flat rows", &frame, &|s, d| {
        rows.xrgb2101010(s, d, alpha)
    });
}

#[path = "patches/pool.rs"]
mod pool;
