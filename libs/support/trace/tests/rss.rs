//! Resident memory reporting for the lane benchmark.
#[path = "../benches/profile_lane/rss.rs"]
mod rss;

#[test]
fn resident_pages_and_signed_changes() {
    assert_eq!(rss::kib("20 5", 4096), Some(20));
    assert_eq!(rss::kib("20 5", 65536), Some(320));
    assert_eq!(rss::delta(Some(320), Some(20)), "-300 KiB");
    assert_eq!(rss::delta(rss::read(), rss::kib("", 4096)), "unavailable");
}
