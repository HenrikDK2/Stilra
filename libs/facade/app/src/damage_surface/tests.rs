use super::*;
use stilra_ui::damage::pixel_rows;
use stilra_wlclient::Scale;

fn submitted(changes: &Damage, full: Rect, scale: Scale) -> Vec<Rect> {
    regions(changes, full, scale)
        .map(|damage| match damage {
            SurfaceDamage::Buffer {
                x,
                y,
                width,
                height,
            } => Rect::new(x, y, width, height),
            _ => panic!("expected buffer coordinates"),
        })
        .collect()
}

#[test]
fn separate_changes_stay_sparse_and_clipped() {
    let full = Rect::new(0, 0, 1920, 1080);
    let mut changes = Damage::default();
    changes.add(Rect::new(-1, -1, 17, 17));
    changes.add(Rect::new(1904, 1064, 19, 19));
    changes.add(Rect::new(1928, 3, 5, 5));

    for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
        let expected = [Rect::new(0, 0, 16, 16), Rect::new(1904, 1064, 16, 16)];
        assert_eq!(
            submitted(&changes, full, scale),
            expected.map(|r| r.scaled(scale))
        );
    }
}

#[test]
fn fragmented_changes_remain_bounded_and_cover_every_pixel() {
    let full = Rect::new(0, 0, 240, 32);
    let mut changes = Damage::default();
    let dots = (0..60).map(|i| Rect::new(i * 4, 10, 1, 1));
    for dot in dots.clone() {
        changes.add(dot);
    }
    let regions = submitted(&changes, full, Scale::ONE);
    assert!(regions.len() <= 8);
    for dot in dots {
        assert!(regions.iter().any(|r| r.intersection(dot) == dot));
    }
    changes.add(full);
    assert_eq!(submitted(&changes, full, Scale::ONE), [full]);
}

#[test]
fn packed_bands_use_one_write_and_partial_rows_preserve_padding() {
    for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
        let surface = Rect::new(0, 0, 81, 69).scaled(scale);
        for band in [Rect::new(0, 64, 81, 5), Rect::new(2, 1, 72, 64)] {
            let area = band.scaled(scale);
            let pixels: Vec<_> = (1..=area.width as u32 * area.height as u32).collect();
            for padding in [0, 7] {
                let stride = surface.width as usize + padding;
                let mut expected = vec![0; stride * surface.height as usize];
                let mut actual = expected.clone();
                let mut writes = 0;
                for (range, row) in
                    pixel_rows(band, scale, stride).zip(pixels.chunks_exact(area.width as usize))
                {
                    expected[range].copy_from_slice(row);
                }
                write_band(area, stride, &pixels, |offset, slice| {
                    actual[offset..offset + slice.len()].copy_from_slice(slice);
                    writes += 1;
                });
                assert_eq!(actual, expected);
                assert_eq!(
                    writes,
                    if stride == area.width as usize {
                        1
                    } else {
                        area.height
                    }
                );
            }
        }
    }
}

const ROWS: i32 = 40;
const COLUMNS: i32 = 6;

/// Logical row `y` of a list scrolled to `position` shows content row `y + position`.
fn paint_rows(pixels: &mut [u32], rows: impl Iterator<Item = i32>, position: i32, scale: Scale) {
    let stride = Rect::new(0, 0, COLUMNS, 1).scaled(scale).width as usize;

    for y in rows {
        let row = Rect::new(0, y, COLUMNS, 1).scaled(scale);

        for line in row.y..row.bottom() {
            let start = line as usize * stride;
            pixels[start..start + stride].fill((y + position + 1) as u32);
        }
    }
}

fn scrolled_by_copy(scale: Scale, from: i32, to: i32) -> (Vec<u32>, bool) {
    let area = Rect::new(0, 0, COLUMNS, ROWS);
    let physical = area.scaled(scale);
    let stride = physical.width as usize;
    let mut pixels = vec![0; stride * physical.height as usize];
    paint_rows(&mut pixels, 0..ROWS, from, scale);

    let old = Scroll {
        area,
        position: from,
        highlight: None,
    };
    let new = Scroll {
        position: to,
        ..old
    };
    let mut dirty = Damage::default();
    let mut copied = false;
    new.repaint(
        Some(old),
        stride,
        scale,
        &mut dirty,
        |source, target, count| {
            copied = true;
            pixels.copy_within(source..source + count, target);
        },
    );

    for rect in dirty.rects() {
        paint_rows(&mut pixels, rect.y..rect.bottom(), to, scale);
    }

    (pixels, copied)
}

#[test]
fn fractional_scroll_copy_matches_a_full_repaint() {
    for (units, delta) in [(150, 4), (150, -8), (180, 2), (180, -6), (240, 3), (120, 5)] {
        let scale = Scale::from_units(units);
        assert_eq!(delta % scroll_step(scale), 0);
        let (pixels, copied) = scrolled_by_copy(scale, 20, 20 + delta);
        let mut expected = vec![0; pixels.len()];
        paint_rows(&mut expected, 0..ROWS, 20 + delta, scale);

        assert!(copied, "scale {units} delta {delta} should copy");
        assert_eq!(pixels, expected, "seam at scale {units} delta {delta}");
    }
}

#[test]
fn fractional_scroll_off_the_pixel_grid_repaints_everything() {
    let scale = Scale::from_units(180);
    let (pixels, copied) = scrolled_by_copy(scale, 20, 21);
    let mut expected = vec![0; pixels.len()];
    paint_rows(&mut expected, 0..ROWS, 21, scale);

    assert!(!copied);
    assert_eq!(pixels, expected);
}

#[test]
fn scroll_step_is_the_smallest_whole_pixel_move() {
    let steps = [(120, 1), (240, 1), (150, 4), (180, 2), (138, 20)];
    for (units, step) in steps {
        assert_eq!(scroll_step(Scale::from_units(units)), step, "{units}");
    }
}
