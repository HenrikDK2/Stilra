//! The idle Lock stage starts a lock program only when the session is not already locked.

use super::test_client::Pair;
use std::time::Duration;

#[stilra_unit::test]
fn idle_lock_stage_skips_an_already_locked_session() {
    let mut pair = Pair::new();
    pair.state.session.idle.config.lock = Some(Duration::ZERO);
    pair.state.session.idle.config.on_battery = 1.;
    pair.evaluate(stilra_sys::time::monotonic_ns());
    assert_eq!(
        pair.state.session.idle.lock_starts, 1,
        "an unlocked session locks"
    );

    // Locked, every later idle cycle must leave the held lock alone.
    pair.state.session.lock.set_locked(true);

    for _ in 0..3 {
        pair.input();
        pair.evaluate(stilra_sys::time::monotonic_ns());
    }

    assert_eq!(
        pair.state.session.idle.lock_starts, 1,
        "no second lock client"
    );
}
