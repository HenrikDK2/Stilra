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
        raster.rows(&mut output, 0, &taps, &mut [[0.; 3]; 4], true);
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
        raster.rows(&mut output, 0, &taps, &mut [[0.; 3]; 18], true);

        assert_eq!(output, reference);
    }
}
