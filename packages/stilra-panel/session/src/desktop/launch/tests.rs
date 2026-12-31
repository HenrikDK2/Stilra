#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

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
    assert_eq!(launches.items[0].deadline(SETTLE, FADE), end);
}

#[test]
fn late_map_and_timeout_preserve_existing_fades() {
    let (mut launches, start) = launched();
    let mapped = start + Duration::from_millis(1100);
    assert_eq!(launches.glow("app", mapped).unwrap().icon_y(), -4);
    Launches::settle(&mut launches.items[0], mapped);
    assert_eq!(launches.glow("app", mapped).unwrap().icon_y(), 0);
    assert_eq!(launches.items[0].deadline(SETTLE, FADE), mapped + SETTLE);
    let (launches, start) = launched();
    assert_eq!(
        launches.items[0].deadline(SETTLE, FADE),
        start + WAIT + FADE
    );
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
    assert!(launches.keys().any(|key| key == "app"));
}

#[test]
fn static_pending_tile_expires_with_a_single_wakeup() {
    use std::os::unix::fs::DirBuilderExt;
    use stilra_sys::{time::monotonic_ns, vclock_control};

    // The clock is process-wide. Give just this test a private journey page
    // before its first read, even when other panel tests run in parallel.
    const CHILD: &str = "STILRA_PANEL_CLOCK_TEST";
    if std::env::var_os(CHILD).is_none() {
        let root = std::env::temp_dir().join(format!("panel-clock-{}", std::process::id()));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&root)
            .unwrap();
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        stilra_journey::clock_page(&root, &mut command).unwrap();
        let result = command
            .args([
                "--exact",
                "desktop::launch::tests::static_pending_tile_expires_with_a_single_wakeup",
            ])
            .env(CHILD, "1")
            .output();
        std::fs::remove_dir_all(root).unwrap();
        let child = result.unwrap();
        assert!(child.status.success(), "{child:?}");
        assert!(
            String::from_utf8_lossy(&child.stdout).contains("1 passed"),
            "{child:?}"
        );
        return;
    }

    vclock_control::freeze().unwrap();
    let (mut launches, start) = launched();
    assert!(launches.wakeup_ns().is_none());
    launches.animate = false;
    assert_eq!(launches.keys().next(), Some("app"));
    assert!(!launches.contains("app"));
    assert_eq!(launches.static_deadline(), Some(start + WAIT));
    let expected = monotonic_ns() + WAIT.as_nanos() as u64;
    vclock_control::advance(Duration::from_secs(8)).unwrap();
    assert!(launches.wakeup_ns().unwrap().abs_diff(expected) < 1_000_000);
    launches.items[0].resolved = true;
    let mut apps = AppGroups::with_applications(stilra_desktop_entries::Applications::scan(&[]));
    assert!(!launches.update(&mut apps, &HashMap::new()));
    vclock_control::advance(Duration::from_secs(3)).unwrap();
    assert!(launches.update(&mut apps, &HashMap::new()));
    assert!(launches.wakeup_ns().is_none());
    assert!(launches.keys().next().is_none());
}
