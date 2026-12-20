use super::*;

fn covers(outer: Rect, x: i32, y: i32) -> bool {
    x >= outer.x && x < outer.x + outer.w && y >= outer.y && y < outer.y + outer.h
}

#[test]
fn fractional_destination_damage_never_misses_a_touched_pixel() {
    // 7x5 buffer shown at 4x3 logical: edges fall inside buffer pixels.
    let geometry = Geometry {
        destination: Some((4, 3)),
        ..Geometry::default()
    };

    for (x, y, w, h) in [(0, 0, 1, 1), (1, 1, 2, 1), (3, 2, 1, 1), (0, 0, 4, 3)] {
        let mapped = geometry
            .viewport_damage(Rect::new(x, y, w, h), (7, 5))
            .unwrap();

        for bx in 0..7 {
            for by in 0..5 {
                // Buffer pixel (bx, by) spans these logical ranges.
                let touches = bx * 4 < (x + w) * 7
                    && (bx + 1) * 4 > x * 7
                    && by * 3 < (y + h) * 5
                    && (by + 1) * 3 > y * 5;

                assert!(!touches || covers(mapped, bx, by), "({bx},{by}) missed");
            }
        }
    }
}

#[test]
fn rotated_and_cropped_damage_covers_the_pixels_it_shows() {
    // 6x4 buffer (4x6 once a 90/270 transform turns it) cropped at 1,1 size 2x3.
    for transform in 0..8 {
        let geometry = Geometry {
            transform: Transform(transform),
            source: Some([1., 1., 2., 3.]),
            ..Geometry::default()
        };

        let swapped = Transform(transform).swaps_axes();
        let (oriented_w, oriented_h) = if swapped { (4, 6) } else { (6, 4) };
        let (right, bottom) = (oriented_w - 1, oriented_h - 1);
        let mapped = geometry
            .viewport_damage(Rect::new(0, 1, 2, 1), (6, 4))
            .unwrap();

        // Oriented pixels (1..3, 2) are the damage; check where they sit.
        for x in 1..3 {
            let (bx, by) = match transform {
                1 => (bottom - 2, x),
                2 => (right - x, bottom - 2),
                3 => (2, right - x),
                4 => (right - x, 2),
                5 => (2, x),
                6 => (x, bottom - 2),
                7 => (bottom - 2, right - x),
                _ => (x, 2),
            };

            assert!(covers(mapped, bx, by), "transform {transform}: ({bx},{by})");
        }
    }
}

#[test]
fn huge_destination_is_rejected() {
    let geometry = Geometry {
        destination: Some((i32::MAX, i32::MAX)),
        ..Geometry::default()
    };

    assert_eq!(
        geometry.place((1, 1), Scale::ONE).err(),
        Some(Invalid::TooLarge)
    );

    let geometry = Geometry {
        destination: Some((MAX_DESTINATION, 1)),
        ..Geometry::default()
    };

    assert!(geometry.place((1, 1), Scale::ONE).is_ok());
}

#[test]
fn sub_half_texel_source_crop_is_at_least_one_pixel() {
    let geometry = Geometry {
        source: Some([3.75, 3.75, 0.25, 0.25]),
        destination: Some((4, 4)),
        ..Geometry::default()
    };

    let placement = geometry.place((4, 4), Scale::ONE).unwrap();
    assert_eq!(placement.crop.2, 1);
    assert_eq!(placement.crop.3, 1);
    assert!(placement.crop.0 + placement.crop.2 <= 4);
    assert!(placement.crop.1 + placement.crop.3 <= 4);
}
