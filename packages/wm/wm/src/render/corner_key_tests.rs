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
