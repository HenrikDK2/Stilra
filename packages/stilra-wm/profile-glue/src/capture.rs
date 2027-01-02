use stilra_trace::profile;
use wm_state::State;

const SECOND: u64 = 1_000_000_000;

pub(crate) fn test_stall() -> Option<u64> {
    let ns = stilra_sys::test_string!("WM_TEST_PROFILE_STALL_NS")?
        .parse::<u64>()
        .ok()?;

    (ns > 0 && ns <= 250_000_000).then_some(ns)
}

pub(crate) fn test_lanes(headless: bool, marker: u64) {
    const PRODUCERS: usize = 17;

    if !headless || marker != 0 || test_stall().is_none() {
        return;
    }

    // Keep every claimed lane live until every test producer has written.
    let written = std::sync::Barrier::new(PRODUCERS);
    std::thread::scope(|scope| {
        for _ in 0..PRODUCERS {
            scope.spawn(|| {
                stilra_trace::profile::instant!("profile-test-lane");
                written.wait();
            });
        }
    });
}

pub(crate) fn flush(state: &mut State) {
    let automatic = state.diagnostics.capture.take_automatic();
    let save = state.diagnostics.capture.take_save();

    if let Some((since, stop)) = save
        && profile::enabled()
    {
        let since = since.to_string();
        let mut command = vec!["stilra-profile", "_rolling", "manual", &since];
        command.extend(stop.then_some("stop"));

        if let Err(error) = state.session.programs.run_session(&command) {
            crate::control::notify(state, &format!("Could not start stilra-profile: {error}"));
        }
    }

    let Some(trigger) = automatic.filter(|_| profile::enabled()) else {
        return;
    };

    let cutoff = stilra_sys::time::monotonic_ns().saturating_sub(10 * SECOND);
    let _ = state.session.programs.run_session(&[
        "stilra-profile",
        "_rolling",
        trigger,
        &cutoff.to_string(),
    ]);
}
