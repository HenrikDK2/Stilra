use super::*;

fn rect(x: i32, y: i32, width: u32, height: u32) -> Area {
    Area {
        x,
        y,
        width,
        height,
    }
}

fn span(area: Option<Area>) -> Option<(i32, i32, u32, u32)> {
    area.map(|area| (area.x, area.y, area.width, area.height))
}

/// Whether every bilinear tap of each pixel `inner` returns lies in `rect`.
fn taps_inside(rect: Area, buffer: (u32, u32), physical: (u32, u32)) -> bool {
    let Some(inner) = inner(rect, buffer, physical) else {
        return true;
    };
    let inside = |pixel: i32, start: i32, len: u32, buffer: u32, physical: u32| {
        let scale = f64::from(buffer) / f64::from(physical);
        let center = (f64::from(pixel) + 0.5) * scale - 0.5;
        let first = (center.floor() as i64).clamp(0, i64::from(buffer) - 1);
        let second = (first + 1).min(i64::from(buffer) - 1);
        first >= i64::from(start) && second < i64::from(start) + i64::from(len)
    };
    (inner.x..inner.x + inner.width as i32)
        .all(|x| inside(x, rect.x, rect.width, buffer.0, physical.0))
        && (inner.y..inner.y + inner.height as i32)
            .all(|y| inside(y, rect.y, rect.height, buffer.1, physical.1))
}

#[test]
fn whole_buffer_covers_the_target() {
    let buffer = (4380, 2504);
    let physical = (2519, 1440);

    assert_eq!(
        span(inner(rect(0, 0, 4380, 2504), buffer, physical)),
        Some((0, 0, 2519, 1440))
    );
}

#[test]
fn inner_pixels_only_tap_the_window() {
    let buffer = (4380, 2504);
    for physical in [(2519, 1440), (3504, 2003), (2920, 1669)] {
        for window in [
            rect(100, 200, 300, 40),
            rect(0, 0, 17, 9),
            rect(4000, 2400, 380, 104),
            rect(1, 1, 4, 4),
            rect(2190, 0, 3, 2504),
        ] {
            assert!(taps_inside(window, buffer, physical), "{physical:?}");
        }
    }
}

#[test]
fn thin_windows_yield_nothing() {
    assert!(inner(rect(100, 100, 1, 1), (4380, 2504), (2519, 1440)).is_none());
}
