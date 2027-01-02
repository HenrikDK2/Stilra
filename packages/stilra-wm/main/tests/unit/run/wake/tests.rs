use stilra_journey::testing::PassHarness;
use stilra_sys::event::{Poll, Timer};
use wm::internals::run::wake::serve;
use wm_ops_base::session::notice::SessionNoticeState as _;

/// One `epoll_wait` returns up to 64 tokens. Serving one of them can move or stop a timer
/// whose own token is still waiting in the batch, so its expiry is gone when that is served.
#[stilra_unit::test]
fn a_timer_moved_by_an_earlier_wakeup_of_the_batch_keeps_the_session() {
    let (harness, _client) = PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    let poll = state.sync.poll.clone();
    state.show_notice("moved");

    for token in [
        10,
        wm_color_ops::night_light::TOKEN,
        wm_seat_model::idle::TOKEN,
    ] {
        serve(&mut state, token, &poll, 60_000).unwrap_or_else(|error| {
            panic!("token {token} ended the compositor: {error}");
        });
    }

    assert!(
        state.overlays.banner.is_some(),
        "a stale wakeup must not end the notice shown since"
    );
}

#[stilra_unit::test]
fn one_wait_reports_a_timer_that_the_wakeup_before_it_moves() {
    let poll = Poll::new().unwrap();
    let [first, second] = [1, 2].map(|token| Timer::registered(&poll, token).unwrap());
    first.set(1).unwrap();
    second.set(1).unwrap();
    for timer in [&first, &second] {
        stilra_sys::event::wait_readable(
            std::os::fd::AsFd::as_fd(timer),
            std::time::Duration::from_secs(5),
        )
        .unwrap();
    }
    let mut batch = [0; 64];
    assert_eq!(poll.wait_batch(&mut batch).unwrap(), 2);

    assert!(first.expired().unwrap());
    second.set(3_600_000_000_000).unwrap();
    assert!(!second.expired().unwrap());
}
