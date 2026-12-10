//! Corner detection from the probe blocks alone, as `buffer_corners` copies them.
use super::{Corners, Rect};
use std::cell::Cell;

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
    use super::{Placement, Source, buffer_region};
    use crate::output::scale::surface::Transform;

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
