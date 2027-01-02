use wm_ops_base::profile::surfaces::owner_start_ticks;
use wm_profile_report::compositor::observe;

#[stilra_unit::test]
fn owner_observation_does_not_change_compositor_state() {
    let (harness, _client) = stilra_journey::testing::PassHarness::new(false);
    let (_display, state) = harness.into_parts();
    let before = (
        state.frame.len(),
        state.surfaces.len(),
        state.dirty.is_empty(),
        state.shm.warm.memory_spans(),
    );
    let observation = observe(&state).unwrap();
    assert_eq!(
        before,
        (
            state.frame.len(),
            state.surfaces.len(),
            state.dirty.is_empty(),
            state.shm.warm.memory_spans()
        )
    );
    assert_eq!(observation.pid, std::process::id());
    assert_eq!(
        Some(observation.process_start_ticks),
        owner_start_ticks(observation.pid)
    );
    assert!(!observation.truncated);
    assert!(observation.window_ns.0 <= observation.window_ns.1);
}
