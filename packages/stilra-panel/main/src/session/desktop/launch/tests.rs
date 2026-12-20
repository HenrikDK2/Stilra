use super::*;

fn launched() -> (Launches, Instant) {
    let mut launches = Launches {
        divisor: 1,
        wait: WAIT,
        settle: SETTLE,
        fade: FADE,
        ..Default::default()
    };
    launches.started(Some(1), "app".into(), None);
    let start = launches.items[0].expires - WAIT;
    (launches, start)
}

#[test]
fn same_batch_map_completes_only_the_first_bounce() {
    let (mut launches, start) = launched();
    Launches::settle(&mut launches.items[0], start);
    for ms in [0, 100, 400, 600, 799] {
        let age = Duration::from_millis(ms);
        let sample = launches.glow("app", start + age).unwrap();
        assert_eq!(sample.icon_y(), PulseGlow::sample(age).icon_y());
    }
    let end = start + PulseGlow::PERIOD;
    assert!(launches.items[0].active(end - Duration::from_nanos(1), SETTLE, FADE));
    assert!(!launches.items[0].active(end, SETTLE, FADE));
}

#[test]
fn late_map_and_timeout_preserve_existing_fades() {
    let (mut launches, start) = launched();
    let mapped = start + Duration::from_millis(1100);
    assert_eq!(launches.glow("app", mapped).unwrap().icon_y(), -4);
    Launches::settle(&mut launches.items[0], mapped);
    assert_eq!(launches.glow("app", mapped).unwrap().icon_y(), 0);
    assert!(!launches.items[0].active(mapped + SETTLE, SETTLE, FADE));
    let (launches, start) = launched();
    assert!(launches.items[0].active(start + WAIT, SETTLE, FADE));
    assert!(!launches.items[0].active(start + WAIT + FADE, SETTLE, FADE));
}

#[test]
fn newest_launch_wins_and_disabled_motion_requests_no_tile_damage() {
    let (mut launches, _) = launched();
    let age = Duration::from_millis(400);
    launches.items[0].expires -= age;
    launches.items[0].first_cycle_end -= age;
    launches.started(Some(2), "app".into(), None);
    let start = launches.items[1].expires - WAIT;
    launches.matched(1);
    assert_eq!(launches.glow("app", start).unwrap().icon_y(), 0);
    assert_eq!(launches.glow("app", start + age).unwrap().icon_y(), -4);
    assert!(launches.contains("app"));
    launches.animate = false;
    assert!(!launches.contains("app"));
    assert!(launches.glow("app", start).is_none());
    assert_eq!(launches.keys().count(), 0);
}
