use super::*;

fn inventory_time(row: &Row, expected: u64) {
    let mut bytes = Vec::new();
    drm::write(&mut bytes, &row.drm).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    assert!(
        text.contains(&format!("\"fd_inventory_ns\":{expected},")),
        "{text}"
    );
}

#[test]
fn late_selected_empty_process_retries_on_its_second_heavy_sample() {
    let mut tracks = Vec::new();
    let track = track_for(&mut tracks, u32::MAX, Source::Client);
    inventory_time(&measure(track, 100, 400, true), 100);
    inventory_time(&measure(track, 150, 400, false), 100);
    assert_eq!(track.drm_heavy, 1);
    inventory_time(&measure(track, 200, 430, true), 200);
    inventory_time(&measure(track, 300, 431, true), 200);
    assert_eq!(track.drm_heavy, 3);
}

#[test]
fn descriptor_refresh_period_counts_only_selected_heavy_samples() {
    let mut tracks = Vec::new();
    let track = track_for(&mut tracks, u32::MAX, Source::Client);
    for selected in 1..=31 {
        let now = selected * 100;
        let expected = match selected {
            1 => 100,
            2..=30 => 200,
            _ => 3100,
        };
        inventory_time(&measure(track, now, selected * 30 + 1, true), expected);
    }
    assert_eq!(track.drm_heavy, 31);
}
