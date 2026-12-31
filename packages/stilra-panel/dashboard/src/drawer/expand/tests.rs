#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

fn open(height: i32) -> Expand {
    let mut expand = Expand::default();
    expand.snap(0, height);
    expand
}

#[test]
fn shrink_keeps_the_old_extent_until_it_lands() {
    let (mut expand, start) = (open(400), Instant::now());

    assert!(expand.step_with((0, 150), start, true));
    assert_eq!(
        (expand.height, expand.extent(), expand.laid_out(0, 150)),
        (400, 400, 400)
    );

    let mid = start + motion_time(DURATION_MS) / 2;
    assert!(expand.step_with((0, 150), mid, true));
    assert!((151..400).contains(&expand.height), "{}", expand.height);
    assert_eq!(expand.extent(), expand.height.max(150));

    let end = start + Duration::from_secs(60);
    assert!(!expand.step_with((0, 150), end, true));
    assert_eq!(
        (expand.height, expand.extent(), expand.laid_out(0, 150)),
        (150, 150, 150)
    );
}

#[test]
fn grow_reserves_the_target_before_moving() {
    let (mut expand, start) = (open(100), Instant::now());

    assert!(expand.step_with((0, 300), start, true));
    assert_eq!((expand.height, expand.extent()), (100, 300));
    assert!(!expand.step_with((0, 300), start + Duration::from_secs(60), true));
    assert_eq!((expand.height, expand.full_height), (300, 300));
}

#[test]
fn animations_off_jump_to_the_new_height() {
    let (mut expand, start) = (open(400), Instant::now());

    assert!(!expand.step_with((0, 150), start, false));
    assert_eq!(
        (expand.height, expand.extent(), expand.moving()),
        (150, 150, false)
    );
    assert!(!expand.step_with((0, 380), start, false));
    assert_eq!(expand.height, 380);
}

/// The speed comes from the process environment, so the checks run in a child of their own.
#[test]
fn rows_and_notice_cards_move_at_the_sessions_motion_speed() {
    const NAME: &str =
        "drawer::expand::tests::rows_and_notice_cards_move_at_the_sessions_motion_speed";
    const CHILD: &str = "STILRA_PANEL_SPEED_CHILD";

    if std::env::var_os(CHILD).is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", NAME])
            .env_clear()
            .envs([(CHILD, "1"), ("STILRA_MOTION_SPEED", "2")])
            .output()
            .unwrap();
        assert!(status.status.success(), "{status:?}");
        assert!(
            String::from_utf8_lossy(&status.stdout).contains("1 passed"),
            "{status:?}"
        );
        return;
    }

    let now = Instant::now();
    let mut slide = crate::details::slide::Slide::between(&[(1, 0)], &[(1, 40)], now);
    assert!(slide.step(now + Duration::from_millis(90), true));
    assert!(!slide.step(now + Duration::from_millis(110), true));

    let mut cards = crate::drawer::Presence::default();
    cards.leave(1, 0, 0);
    assert!(cards.finished(70_000_000, true).is_none());
    assert_eq!(cards.finished(90_000_000, true), Some(vec![1]));
}
