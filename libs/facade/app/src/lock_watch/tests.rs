use super::{Retry, Screen, Supervision, after_exit};
use std::time::Duration;

#[test]
fn supervised_child_exit_cannot_restart_a_recovered_lock() {
    let mut screen = Screen {
        supervision: Supervision::Watching,
        running: true,
        wanted: false,
        drawn: true,
        ..Screen::default()
    };
    assert_eq!(screen.ended(false), Retry::Stop);
    assert!(
        screen.drawn,
        "replacement frame still releases the sleep delay"
    );
    assert!(!screen.wanted, "a late child exit must not relock");
}

#[test]
fn crashed_lock_screen_is_respawned_with_backoff() {
    assert_eq!(after_exit(true, 0), Retry::Stop);
    assert_eq!(
        after_exit(false, 1),
        Retry::After(Duration::from_millis(500))
    );
    assert_eq!(
        after_exit(false, 2),
        Retry::After(Duration::from_millis(1000))
    );
    assert_eq!(after_exit(false, 19), Retry::After(Duration::from_secs(30)));
    assert_eq!(after_exit(false, 20), Retry::Stop);
}
