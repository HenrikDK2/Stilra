//! Corner detection from the probe blocks alone, as `buffer_corners` copies them.
use std::cell::Cell;
use wm_commit_pixels::corner_key::{detect_corners, has_pixel_corners};
use wm_core_api::layout::Rect;
use wm_surface_model::look::Corners;
use wm_window::outline::corner_probe_area;

/// Alpha of a window at `geometry` whose corners are rounded by `radius`, inside an
/// image with a transparent margin.
fn rounded(geometry: Rect, radius: i32) -> impl Fn(i32, i32) -> u8 {
    move |column, row| {
        let inside = (geometry.x..geometry.x + geometry.w).contains(&column)
            && (geometry.y..geometry.y + geometry.h).contains(&row);

        if !inside {
            return 0;
        }

        let near = |value: i32, start: i32, size: i32| {
            if value < start + radius {
                Some(start + radius - value)
            } else if value >= start + size - radius {
                Some(value - (start + size - radius - 1))
            } else {
                None
            }
        };

        match (
            near(column, geometry.x, geometry.w),
            near(row, geometry.y, geometry.h),
        ) {
            (Some(dx), Some(dy)) if dx * dx + dy * dy > radius * radius => 0,
            _ => 255,
        }
    }
}

#[test]
fn detection_reads_only_the_probe_blocks() {
    let geometry = Rect::new(24, 16, 900, 600);

    for (radius, limit) in [(0, 36), (8, 36), (12, 36), (30, 36), (10, 20)] {
        let alpha = rounded(geometry, radius);
        let blocks = Corners::probe_blocks(geometry, limit);
        let outside = Cell::new(0);
        let corners = Corners::detect(geometry, limit, |column, row| {
            let covered = blocks.iter().any(|block| {
                (block.x..block.x + block.w).contains(&column)
                    && (block.y..block.y + block.h).contains(&row)
            });

            if !covered {
                outside.set(outside.get() + 1);
            }

            alpha(column, row)
        });

        assert_eq!(
            outside.get(),
            0,
            "radius {radius}: reads outside the blocks"
        );
        assert_eq!(
            corners.rounded(),
            radius > 0,
            "radius {radius}: detected {}",
            corners.radius()
        );

        if radius > 0 {
            assert!(
                (corners.radius() - radius).abs() <= 3,
                "radius {radius} detected as {}",
                corners.radius()
            );
        }
    }
}

/// A probe block sampled from its `buffer_region` alone matches sampling the whole
/// buffer through a fractional-scale placement.
#[test]
fn placed_region_samples_like_the_whole_buffer() {
    use wm_commit_pixels::corner_key::buffer_region;
    use wm_output::scale::resample::Source;
    use wm_output::scale::surface::Placement;
    use wm_output::scale::surface::Transform;

    let (buffer_w, buffer_h) = (800, 520);
    let bounds = Rect::new(0, 0, buffer_w, buffer_h);
    let alpha = rounded(Rect::new(20, 14, 760, 490), 10);
    let mut pixels = vec![0u8; (buffer_w * buffer_h * 4) as usize];

    for row in 0..buffer_h {
        for column in 0..buffer_w {
            let offset = ((row * buffer_w + column) * 4) as usize;
            pixels[offset + 3] = alpha(column, row);
            pixels[offset] = (column * 7 + row * 3) as u8;
        }
    }

    let whole = Source {
        pixels: &pixels,
        width: buffer_w,
        height: buffer_h,
        ten_bit: false,
    };

    for crop in [(0, 0, buffer_w, buffer_h), (6, 4, 780, 500)] {
        let placement = Placement {
            subpixels: [0; 4],
            logical: (crop.2, crop.3),
            physical: (crop.2 * 115 / 100, crop.3 * 115 / 100),
            crop,
            transform: Transform::default(),
        };

        let geometry = Rect::new(0, 0, placement.physical.0, placement.physical.1);

        for probe in Corners::probe_blocks(geometry, 36) {
            let region = buffer_region(probe, &placement).clip(bounds);
            let mut copy = Vec::new();

            for row in region.y..region.y + region.h {
                let start = ((row * buffer_w + region.x) * 4) as usize;
                copy.extend_from_slice(&pixels[start..start + region.w as usize * 4]);
            }

            let part = Source {
                pixels: &copy,
                width: region.w,
                height: region.h,
                ten_bit: false,
            };

            let shifted = Placement {
                crop: (crop.0 - region.x, crop.1 - region.y, crop.2, crop.3),
                ..placement
            };

            for row in probe.y..probe.y + probe.h {
                for column in probe.x..probe.x + probe.w {
                    assert_eq!(
                        part.sample(&shifted, (column, row)),
                        whole.sample(&placement, (column, row)),
                        "crop {crop:?} at ({column}, {row})"
                    );
                }
            }
        }
    }
}

#[test]
fn sealed_probe_reads_only_the_requested_alpha_bytes() {
    use std::os::unix::fs::FileExt;
    use stilra_sys::memory::{Mapping, anonymous_file, seal_size};
    use wm_commit_pixels::corner_key::hash::Probe;

    let file = anonymous_file().unwrap();
    let mut pixels = [0xff; 64];
    // Two pixels at offset 4 per row with a stride of 20, including a final
    // partial row that ends exactly at the mapping boundary.
    let mut expected = 19_u64;
    for (alpha, at) in [7, 11, 27, 31, 47, 51].into_iter().enumerate() {
        pixels[at] = alpha as u8;
        expected = (expected ^ alpha as u64).wrapping_mul(0x0000_0100_0000_01B3);
    }
    file.write_all_at(&pixels, 0).unwrap();
    seal_size(&file).unwrap();
    let map = Mapping::new(&file, 52).unwrap();
    let mut scratch = Vec::new();
    let mut probe = |offset, (width, rows)| {
        let probe = Probe {
            offset,
            stride: 20,
            width,
            rows,
        };
        wm_commit_pixels::corner_key::hash::hash_block(19, &map, probe, &mut scratch)
    };
    assert_eq!(probe(4, (8, 3)), Some(expected));
    assert_eq!(probe(4, (0, 3)), Some(19));
    assert_eq!(probe(4, (8, 0)), Some(19));
    // A size seal still allows changing RGB and alpha between commits.
    file.write_all_at(&[0x01, 0x02, 0x03], 4).unwrap();
    assert_eq!(probe(4, (8, 3)), Some(expected));
    file.write_all_at(&[0x07], 7).unwrap();
    assert_ne!(probe(4, (8, 3)).unwrap(), expected);
    assert_eq!(scratch.capacity(), 0);
    assert_eq!(
        wm_commit_pixels::corner_key::hash::hash_block(
            19,
            &map,
            Probe {
                offset: 5,
                stride: 20,
                width: 8,
                rows: 3
            },
            &mut scratch
        ),
        None
    );
}

#[test]
fn truncated_unsealed_probe_is_rejected() {
    use stilra_sys::memory::{Mapping, anonymous_file};
    use wm_commit_pixels::corner_key::hash::Probe;
    let file = anonymous_file().unwrap();
    file.set_len(8192).unwrap();
    let map = Mapping::new(&file, 8192).unwrap();
    assert!(!map.sealed());
    file.set_len(4096).unwrap();
    let mut scratch = Vec::new();
    assert_eq!(
        wm_commit_pixels::corner_key::hash::hash_block(
            19,
            &map,
            Probe {
                offset: 0,
                stride: 4096,
                width: 4,
                rows: 2
            },
            &mut scratch
        ),
        None
    );
}

#[test]
fn too_small_for_a_corner_probe_does_not_create_a_readback_key() {
    let (_display, mut state, _client) = wm_testbed::cursor_state();
    let small = &mut state.surfaces[1];
    small.x.window = Some(7);
    small.image.alpha = true;
    small.image.w = 8;
    small.image.h = 8;
    small.image.upload.lazy = true;
    assert!(has_pixel_corners(small));
    assert!(corner_probe_area(small).is_none());
    assert!(detect_corners(&mut state, 1, None) == Corners::default());
    assert!(state.surfaces[1].decoration.corner_key.is_none());
}
