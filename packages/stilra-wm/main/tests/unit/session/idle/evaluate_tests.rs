//! Deadline arithmetic of the idle stages, run through the compositor fixture.

use super::test_client::Pair;
use std::time::Duration;
use wm_idle::evaluate::IdleEvaluateState as _;
use wm_seat_model::idle::NANOS_PER_MILLISECOND;
use wm_session::idle::stage;

#[stilra_unit::test]
fn long_stage_deadline_stays_in_the_future() {
    let mut pair = Pair::new();
    // This is the largest whole-millisecond duration accepted by the config parser.
    pair.state.session.idle.config.dim =
        Some(Duration::from_millis(u64::MAX / NANOS_PER_MILLISECOND));
    pair.state.session.idle.config.on_battery = 1.;
    let now = 2 * NANOS_PER_MILLISECOND;
    let mut next = None;
    pair.state.run_due_stages(now, now, false, &mut next);
    assert_eq!(next, Some(u64::MAX));
    assert_eq!(pair.state.session.idle.fired, [false; stage::COUNT]);
    assert!(!pair.state.session.idle.veil.active());
}
