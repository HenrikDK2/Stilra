use wm_output::scale::{
    Scale,
    resample::Source,
    surface::{Geometry, Transform},
};
#[test]
fn flipped_quarter_turn_roundtrips_wayland_transforms() {
    let mut mismatch = vec![];
    for i in 0..=7 {
        let reference = stilra_scale::Transform::parse(
            [
                "normal",
                "90",
                "180",
                "270",
                "flipped",
                "flipped-90",
                "flipped-180",
                "flipped-270",
            ][i],
        )
        .unwrap();
        let (x, y) = reference.point((0, 0), (2, 1));
        let oriented = reference.size((3, 2));
        let result = Transform(i as u32).to_buffer(stilra_scale::Rect::new(x, y, 1, 1), oriented);
        if (result.x, result.y) != (0, 0) {
            mismatch.push((i, result.x, result.y));
        }
    }
    assert_eq!(mismatch, vec![]);
}
#[test]
fn half_pixel_viewport_samples_midpoint() {
    let geom = Geometry {
        source: Some([0.5, 0.0, 1.0, 1.0]),
        destination: Some((1, 1)),
        ..Default::default()
    };
    let place = geom.place((2, 1), Scale::ONE).unwrap();
    let sample = Source {
        pixels: &[0, 0, 0, 255, 255, 255, 255, 255],
        width: 2,
        height: 1,
        ten_bit: false,
    }
    .sample(&place, (0, 0));
    assert!(
        (127..=128).contains(&sample[0]),
        "{place:?} gave {sample:?}"
    );
}

#[test]
fn fractional_span_is_filtered_in_area_and_point_paths() {
    use wm_output::scale::resample::resample;
    let source = Source {
        pixels: &[0, 0, 0, 255, 255, 255, 255, 255],
        width: 2,
        height: 1,
        ten_bit: false,
    };
    let geom = Geometry {
        source: Some([0.25, 0., 1.5, 1.]),
        destination: Some((2, 1)),
        ..Default::default()
    };
    let place = geom.place((2, 1), Scale::ONE).unwrap();
    assert!(!place.is_identity((2, 1)));
    let mut out = [0; 8];
    resample(&source, &place, &mut out, (0, 0, 2, 1));
    for (x, expected) in [32u8, 223].into_iter().enumerate() {
        assert!(out[x * 4].abs_diff(expected) <= 1);
        assert!(source.sample(&place, (x as i32, 0))[0].abs_diff(expected) <= 1);
    }
}

/// The vector and tiled paths round each axis. Truncation there made scaled windows darker.
#[test]
fn scaled_areas_match_the_exact_filter_without_a_bias() {
    use wm_output::scale::resample::resample;
    let (width, height) = (160, 90);
    let mut seed = 1u32;
    let pixels: Vec<u8> = (0..width * height * 4)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        })
        .collect();
    let source = Source {
        pixels: &pixels,
        width,
        height,
        ten_bit: false,
    };

    for physical in [(200, 113), (120, 68), (96, 54), (320, 180), (20, 11)] {
        let geometry = Geometry {
            destination: Some(physical),
            ..Default::default()
        };
        let place = geometry.place((width, height), Scale::ONE).unwrap();
        let mut out = vec![0; (physical.0 * physical.1 * 4) as usize];
        resample(&source, &place, &mut out, (0, 0, physical.0, physical.1));
        let mut difference = 0;

        for (index, pixel) in out.as_chunks::<4>().0.iter().enumerate() {
            let at = (index as i32 % physical.0, index as i32 / physical.0);
            for (scaled, exact) in pixel.iter().zip(source.sample(&place, at)) {
                assert!(scaled.abs_diff(exact) <= 1, "{physical:?} at {at:?}");
                difference += i64::from(*scaled) - i64::from(exact);
            }
        }

        // Two rounded halves leave at most 1/4 each, the exact filter 1/8. Truncation left -0.9.
        let bias = difference as f64 / out.len() as f64;
        assert!(bias.abs() <= 0.375, "{physical:?}: {bias}");
    }
}
