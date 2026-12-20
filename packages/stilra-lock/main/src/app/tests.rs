
use super::{clock_changed, submit_key};
use stilra_time::TimeZone;

#[test]
fn clock_damage_tracks_displayed_minutes_including_date_changes() {
    let zone = TimeZone::utc();
    let mut previous = None;
    let mut changed = |seconds| clock_changed(&mut previous, zone.local_time(seconds));

    assert!(changed(0));
    assert!(!changed(59));
    assert!(changed(60));
    assert!(!changed(61));
    assert!(changed(86_400 + 60));
    assert!(changed(86_400));
}
#[test]
fn enter_keys_both_submit() {
    assert!(submit_key(28));
    assert!(submit_key(96));
    assert!(!submit_key(1));
}
