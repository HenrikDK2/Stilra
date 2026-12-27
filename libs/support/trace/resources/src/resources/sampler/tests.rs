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
    let (_, track) = track_for(&mut tracks, u32::MAX, Source::Client);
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
    let (_, track) = track_for(&mut tracks, u32::MAX, Source::Client);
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

#[test]
fn sampler_parks_when_idle_and_wakes_on_activity() {
    use std::time::Instant;

    let _guard = crate::resources::TEST_LOCK.lock().unwrap();
    crate::resources::start();
    crate::resources::set_idle(true);

    // Wait for the sampler to take its idle-entry sample and park.
    let deadline = Instant::now() + Duration::from_secs(2);
    while !SAMPLER_PARKED.load(Acquire) {
        assert!(Instant::now() < deadline, "sampler did not park while idle");
        std::thread::sleep(Duration::from_millis(10));
    }

    let ticks_while_parked = TICKS.load(Relaxed);
    assert!(
        ticks_while_parked >= 1,
        "expected at least one idle-entry sample"
    );

    // Across multiple 4 Hz periods (250 ms each), parked sampler takes 0 ticks.
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(
        TICKS.load(Relaxed),
        ticks_while_parked,
        "parked idle sampler must not wake or tick"
    );

    // Waking the compositor resumes sampling promptly.
    crate::resources::set_idle(false);
    let wake_deadline = Instant::now() + Duration::from_secs(1);
    while TICKS.load(Relaxed) == ticks_while_parked {
        assert!(
            Instant::now() < wake_deadline,
            "sampler did not resume after set_idle(false)"
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    crate::resources::stop();
}

#[test]
fn late_busy_clients_displace_idle_ones() {
    let mut ranked = [(0, usize::MAX); TOP_CLIENTS];
    for index in 0..65 {
        consider(&mut ranked, u64::from(index == 64), index);
    }
    assert_eq!(ranked.map(|(_, index)| index), [64, 0, 1, 2]);
}

#[test]
fn fewer_than_four_clients_leave_slots_empty() {
    let mut ranked = [(0, usize::MAX); TOP_CLIENTS];
    consider(&mut ranked, 0, 6);
    consider(&mut ranked, 0, 2);
    assert_eq!(
        ranked.map(|(_, index)| index),
        [6, 2, usize::MAX, usize::MAX]
    );
}

#[test]
fn first_light_selection_establishes_a_real_baseline() {
    let mut tracks = Vec::new();
    let (_, track) = track_for(&mut tracks, std::process::id(), Source::Client);
    let first = measure(track, 100, 4, false);
    assert!(first.heavy);
    assert!(first.rss > 0);
    inventory_time(&first, 100);
    let next = measure(track, 110, 4, false);
    assert!(!next.heavy);
    assert_eq!(
        (next.voluntary, next.involuntary),
        (first.voluntary, first.involuntary)
    );
    inventory_time(&next, 100);
}

#[test]
fn cached_zero_survives_heavy_tick_but_failed_refresh_clears_observation() {
    let mut tracks = Vec::new();
    let (_, track) = track_for(&mut tracks, u32::MAX, Source::Stilra);
    let mut baseline = measure(track, 100, 1, true);
    baseline.pss_mono_ns = 100;
    baseline.pss = 0;
    track.last = Some(baseline);
    assert_eq!(measure(track, 150, 1, false).pss_mono_ns, 100);
    assert_eq!(measure(track, 200, 2, true).pss_mono_ns, 100);
    assert_eq!(measure(track, 600, 6, true).pss_mono_ns, 0);
    assert_eq!(measure(track, 650, 6, false).pss_mono_ns, 0);
}

#[test]
fn client_skips_task_status_walk_while_stilra_reads_switches() {
    let pid = std::process::id();
    let mut tracks = Vec::new();

    let (_, client) = track_for(&mut tracks, pid, Source::Client);
    client.stat.threads = 4;
    let client_row = measure(client, 100, 1, true);
    assert!(
        client.tids.is_empty(),
        "client must not walk /proc/pid/task"
    );
    assert_eq!((client_row.voluntary, client_row.involuntary), (0, 0));

    let mut own_tracks = Vec::new();
    let (_, stilra) = track_for(&mut own_tracks, pid, Source::Stilra);
    stilra.stat.threads = 4;
    let stilra_row = measure(stilra, 100, 1, true);
    assert!(!stilra.tids.is_empty(), "stilra must walk /proc/pid/task");
    assert!(
        stilra_row.voluntary > 0 || stilra_row.involuntary > 0,
        "own process should report non-zero context switches"
    );
}
