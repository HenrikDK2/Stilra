use super::{BUSY_NS, Downscale, pays};

#[test]
fn only_large_savings_pay() {
    assert!(pays((4380, 2504), (2519, 1440)));
    assert!(!pays((1600, 1000), (1200, 750)));
    assert!(!pays((2519, 1440), (4380, 2504)));
}

#[test]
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

#[test]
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
