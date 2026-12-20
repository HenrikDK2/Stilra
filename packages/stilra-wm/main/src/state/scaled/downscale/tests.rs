use super::*;

#[stilra_unit::test]
fn only_large_savings_pay() {
    assert!(pays((4380, 2504), (2519, 1440)));
    assert!(!pays((1600, 1000), (1200, 750)));
    assert!(!pays((2519, 1440), (4380, 2504)));
}

#[stilra_unit::test]
fn fast_commits_stay_busy_until_quiet() {
    let mut downscale = Downscale::default();
    let ms = 1_000_000;
    // A new surface settles first.
    assert!(downscale.busy(1_000 * ms));
    assert!(!downscale.busy(3_000 * ms));
    assert!(!downscale.busy(3_016 * ms));
    assert!(!downscale.busy(3_032 * ms));
    assert!(downscale.busy(3_048 * ms));
    // One slow commit does not end the busy period.
    assert!(downscale.busy(3_500 * ms));
    assert!(!downscale.busy(5_100 * ms));
}

#[stilra_unit::test]
fn widened_damage_covers_every_changed_physical_pixel() {
    use stilra_sys_vulkan::vk::{Area, downscale_inner};

    let buffer = (4380, 2504);
    for physical in [(2519, 1440), (3504, 2003), (2190, 1252)] {
        let placement = Placement {
            subpixels: [0; 4],
            logical: physical,
            physical,
            crop: (0, 0, buffer.0, buffer.1),
            transform: Default::default(),
        };
        let margin = margin(buffer, physical);
        let bounds = Rect::new(0, 0, buffer.0, buffer.1);
        for damage in [
            Rect::new(100, 200, 1, 1),
            Rect::new(0, 0, 30, 3),
            Rect::new(4370, 2500, 10, 4),
            Rect::new(1234, 777, 400, 2),
        ] {
            let reported = placement.physical_damage(damage.inset_by(-1));
            let written = damage.inset_by(-margin).clip(bounds);
            let area = Area {
                x: written.x,
                y: written.y,
                width: written.w as u32,
                height: written.h as u32,
            };
            let physical = (physical.0 as u32, physical.1 as u32);
            let drawn = downscale_inner(area, (buffer.0 as u32, buffer.1 as u32), physical)
                .map(|a| Rect::new(a.x, a.y, a.width as i32, a.height as i32))
                .unwrap();
            // Every physical pixel whose bilinear taps read changed texels is redrawn.
            let taps = |i: i32, b: i32, p: u32| {
                let pos = (i as f64 + 0.5) * b as f64 / p as f64 - 0.5;
                let first = pos.floor() as i32;
                (first.max(0), (first + 1).min(b - 1))
            };
            for y in reported.y..reported.y + reported.h {
                for x in reported.x..reported.x + reported.w {
                    let (x0, x1) = taps(x, buffer.0, physical.0);
                    let (y0, y1) = taps(y, buffer.1, physical.1);
                    let hit = x1 >= damage.x && x0 < damage.x + damage.w;
                    if hit && y1 >= damage.y && y0 < damage.y + damage.h {
                        let pixel = Rect::new(x, y, 1, 1);
                        assert_eq!(drawn.union(pixel), drawn, "{damage:?} {physical:?}");
                    }
                }
            }
        }
    }
}

#[stilra_unit::test]
fn hidden_downscale_bounds_target_source_and_time() {
    let mut pacing = Downscale::default();
    pacing.busy(1);
    let native = (4380, 2504);
    let physical = (2519, 1440);
    assert!(!pacing.can_park(native, physical, BUSY_NS));
    assert!(pacing.can_park(native, physical, BUSY_NS + 1));
    assert!(!pacing.can_park((5000, 3000), physical, BUSY_NS + 1));
    assert!(!pacing.can_park(native, (3000, 1600), BUSY_NS + 1));
    assert!(!pacing.can_park(native, (1, 0), BUSY_NS + 1));
    assert!(!pacing.can_park((8, 4), (4, 2), BUSY_NS + 1));
}
