//! Check the paired filters against the direct kernel.

use super::*;

#[test]
fn exact_pairs_include_aligned_boxes_but_exclude_half_pixel_crops() {
    let source = Image {
        width: 6,
        height: 4,
        pixels: (0..24)
            .map(|i| match i % 4 {
                0 => 0xff00fe00,
                1 => 0xff01ffff,
                2 => 0x7f13559b,
                _ => 0x003572b0,
            })
            .collect(),
    };
    let mut raster = Raster {
        source: &source,
        background: 0x112233,
        x_axis: Axis {
            input: 6,
            ratio: 2.,
            offset: 1.,
        },
        y_axis: Axis {
            input: 4,
            ratio: 2.,
            offset: 0.,
        },
        stride: 4,
        scaled_width: 2,
    };

    for ratio in [2., 0.5] {
        raster.y_axis.ratio = ratio;
        assert!(raster.exact_pairs());
        let mut reference = [0; 8];
        raster.paint_exact(&mut reference);
        let taps = TapTable::new(&raster.x_axis, raster.scaled_width);
        let mut output = [0; 8];
        raster.rows_exact_pairs(&mut output, 0, &taps);
        assert_eq!(output, reference);
    }

    raster.x_axis.offset = 0.5;
    assert!(!raster.exact_pairs());
}

#[test]
fn exact_pairs_match_direct_kernel_at_edges_and_rounding_ties() {
    let source = Image {
        width: 3,
        height: 2,
        pixels: vec![
            0x003572b0, 0x7f13559b, 0xff020406, 0xff010305, 0xff020406, 0xffbacdef,
        ],
    };

    for ratio in [0.5, 0.375, 0.5 + 2_f64.powi(-19)] {
        let raster = Raster {
            source: &source,
            background: 0x112233,
            x_axis: Axis {
                input: 3,
                ratio,
                offset: 0.125,
            },
            y_axis: Axis {
                input: 2,
                ratio,
                offset: -0.5,
            },
            stride: 11,
            scaled_width: 9,
        };

        assert!(raster.exact_pairs());

        let mut reference = [0; 11 * 7];
        raster.paint_exact(&mut reference);
        let taps = TapTable::new(&raster.x_axis, raster.scaled_width);
        let mut output = [0; 11 * 7];
        raster.rows_exact_pairs(&mut output, 0, &taps);

        assert_eq!(output, reference);
    }
}

#[test]
fn integer_pairs_match_direct_kernel_on_a_lock_preview_upscale() {
    let mut state = 0x2545_f491_u32;
    let pixels = (0..20 * 12)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        })
        .collect();
    let source = Image {
        width: 20,
        height: 12,
        pixels,
    };
    let raster = Raster {
        source: &source,
        background: 0x405060,
        x_axis: Axis {
            input: 20,
            ratio: 0.125,
            offset: 0.,
        },
        y_axis: Axis {
            input: 12,
            ratio: 0.125,
            offset: 0.,
        },
        stride: 160,
        scaled_width: 160,
    };
    assert!(raster.exact_pairs());

    let mut reference = vec![0; 160 * 96];
    raster.paint_exact(&mut reference);
    let taps = TapTable::new(&raster.x_axis, raster.scaled_width);
    let mut output = vec![0; 160 * 96];
    raster.rows_exact_pairs(&mut output[..160 * 40], 0, &taps);
    raster.rows_exact_pairs(&mut output[160 * 40..], 40, &taps);

    assert_eq!(output, reference);
}

/// Every rounding the float lanes can get wrong must fall back to the direct kernel.
#[test]
fn blended_rows_match_the_direct_kernel_for_any_ratio_and_transparency() {
    let mut state = 0x9e37_79b9_u32;
    let mut random = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    let (width, height) = (97, 41);
    let noise: Vec<u32> = (0..width * height).map(|_| random()).collect();
    // Few levels make sums land on and beside exact ties; opaque ones skip the background.
    let ties = noise
        .iter()
        .map(|p| 0xff00_0000 | p & 0x0001_0101)
        .collect();
    let bright = noise
        .iter()
        .map(|p| 0xff00_0000 | p | 0x00fe_fefe)
        .collect();

    for pixels in [noise, ties, bright] {
        let source = Image {
            width,
            height,
            pixels,
        };

        for (out_width, out_height) in [
            (64, 27),
            (96, 40),
            (98, 42),
            (145, 61),
            (291, 123),
            (31, 13),
            (48, 82),
            (13, 5),
            (5, 3),
            (1, 1),
        ] {
            let axis = |input: usize, output: usize| Axis {
                input,
                ratio: input as f64 / output as f64,
                offset: 0.,
            };
            let raster = Raster {
                source: &source,
                background: 0x0044_8811,
                x_axis: axis(width, out_width),
                y_axis: axis(height, out_height),
                stride: out_width + 3,
                scaled_width: out_width,
            };
            let mut reference = vec![7; raster.stride * out_height];
            let mut output = reference.clone();
            raster.paint_exact(&mut reference);
            let taps = Taps::new(TapTable::new(&raster.x_axis, out_width));
            let mut scratch = vec![[0.; 4]; taps.scratch(out_width)];
            let split = out_height / 2;
            let (top, bottom) = output.split_at_mut(raster.stride * split);
            raster.rows_blended(top, 0, &taps, &mut scratch);
            raster.rows_blended(bottom, split, &taps, &mut scratch);
            assert_eq!(output, reference, "{out_width}x{out_height}");
        }
    }
}

#[test]
fn an_unscaled_crop_copies_what_the_direct_kernel_computes() {
    let pixels = (0..10 * 6_u32)
        .map(|i| i.wrapping_mul(0x9e37_79b9) | if i % 3 == 0 { 0xff00_0000 } else { 0 })
        .collect();
    let source = Image {
        width: 10,
        height: 6,
        pixels,
    };

    // Fill crops one axis; an odd overhang still has to blend.
    for (width, height) in [(4, 6), (10, 2), (10, 6), (5, 6), (10, 3)] {
        let axis = |input: usize, output: usize| Axis {
            input,
            ratio: 1.,
            offset: (input - output) as f64 * 0.5,
        };
        let raster = Raster {
            source: &source,
            background: 0x0044_8811,
            x_axis: axis(10, width),
            y_axis: axis(6, height),
            stride: width,
            scaled_width: width,
        };
        let mut reference = vec![0; width * height];
        raster.paint_exact(&mut reference);
        let rendered =
            crate::render(Some(&source), width, height, crate::Mode::Fill, 0x0044_8811).unwrap();
        assert_eq!(rendered, reference, "{width}x{height}");
    }
}
