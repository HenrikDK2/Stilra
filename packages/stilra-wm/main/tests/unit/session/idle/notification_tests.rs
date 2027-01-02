use super::test_client::Event::{Idled, Resumed};
use super::test_client::Pair;
use stilra_sys::time::monotonic_ns;
use wm_idle::evaluate::IdleEvaluateState as _;
use wm_lifecycle::pass::PassState as _;
use wm_seat_model::idle::NANOS_PER_MILLISECOND;

#[stilra_unit::test]
fn notification_minimum_timeout_starts_at_its_creation() {
    for input_only in [false, true] {
        let mut pair = Pair::new();
        let last_input = monotonic_ns().saturating_sub(60_000 * NANOS_PER_MILLISECOND);
        pair.state.session.idle.last_input_ns = last_input;
        let timeout = 10_000;
        let watch = pair.watch(0, timeout, input_only);
        assert_eq!(pair.state.session.idle.last_input_ns, last_input);
        assert!(pair.events(&watch).is_empty());
        let timeout_ns = u64::from(timeout) * NANOS_PER_MILLISECOND;
        pair.evaluate(watch.before + timeout_ns - 1);
        assert!(pair.events(&watch).is_empty());
        pair.evaluate(watch.after + timeout_ns);
        pair.evaluate(watch.after + timeout_ns + 1);
        assert_eq!(pair.events(&watch), [Idled]);
    }
}

#[stilra_unit::test]
fn staggered_notifications_keep_independent_creation_deadlines() {
    let mut pair = Pair::new();
    let last_input = monotonic_ns();
    pair.state.session.idle.last_input_ns = last_input;
    let timeout = 100_000;
    let first = pair.watch(0, timeout, false);
    let second = pair.watch(0, timeout, true);
    assert!(second.before > first.after);
    assert_eq!(pair.state.session.idle.last_input_ns, last_input);
    let timeout_ns = u64::from(timeout) * NANOS_PER_MILLISECOND;
    pair.evaluate(first.after + timeout_ns);
    assert_eq!(pair.events(&first), [Idled]);
    assert!(pair.events(&second).is_empty());
    pair.evaluate(second.after + timeout_ns);
    assert_eq!(pair.events(&first), [Idled]);
    assert_eq!(pair.events(&second), [Idled]);
}

#[stilra_unit::test]
fn zero_timeout_notifications_alternate_when_input_resumes() {
    for input_only in [false, true] {
        let mut pair = Pair::new();
        let watch = pair.watch(0, 0, input_only);
        assert_eq!(pair.events(&watch), [Idled]);
        pair.input();
        pair.pump();
        assert_eq!(pair.events(&watch), [Idled, Resumed]);
        pair.expire();
        assert_eq!(pair.events(&watch), [Idled, Resumed, Idled]);
    }
}

#[stilra_unit::test]
fn input_restarts_a_nonzero_notification_timeout() {
    for input_only in [false, true] {
        let mut pair = Pair::new();
        pair.state.session.idle.last_input_ns = monotonic_ns();
        let watch = pair.watch(0, 20, input_only);
        assert!(pair.events(&watch).is_empty());
        pair.expire();
        assert_eq!(pair.events(&watch), [Idled]);
        pair.input();
        assert_eq!(pair.events(&watch), [Idled, Resumed]);
        pair.expire();
        assert_eq!(pair.events(&watch), [Idled, Resumed, Idled]);
    }
}

#[stilra_unit::test]
fn sandboxed_client_cannot_see_idle_notifier_global() {
    use std::collections::BTreeMap;
    use std::os::unix::net::UnixStream;
    use std::sync::Arc;
    use stilra_journey::testing::PassHarness;
    use wayland_client::Proxy;
    use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notifier_v1::ExtIdleNotifierV1;
    use wm_capture_ops::policy::Origin;
    use wm_capture_ops::policy::Sandbox;

    #[derive(Default)]
    struct Globals {
        globals: BTreeMap<String, u32>,
    }
    stilra_journey::testing::peer::record_globals!(Globals);

    let (harness, unrestricted_stream) = PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    let (server, sandboxed_stream) = UnixStream::pair().unwrap();
    let origin = Origin::new(&server, &state.consent.policy).sandboxed(Arc::new(Sandbox {
        engine: "flatpak".into(),
        app_id: "org.example.Sandboxed".into(),
        instance_id: "1".into(),
    }));
    display
        .handle()
        .insert_client(server, Arc::new(origin))
        .unwrap();

    let mut peers = [
        Some(stilra_journey::testing::peer::Peer::<Globals>::new(
            unrestricted_stream,
        )),
        Some(stilra_journey::testing::peer::Peer::<Globals>::new(
            sandboxed_stream,
        )),
    ];
    stilra_journey::testing::peer::pump(&mut peers, || {
        display.dispatch_clients(&mut state).unwrap();
        state.flush_client_events(&mut display).unwrap();
    });

    let name = ExtIdleNotifierV1::interface().name;
    assert!(peers[0].as_ref().unwrap().probe.globals.contains_key(name));
    assert!(!peers[1].as_ref().unwrap().probe.globals.contains_key(name));
}

#[stilra_unit::test]
fn idle_watches_are_suppressed_while_locked_or_in_greeter() {
    use std::time::Duration;

    for greeter in [false, true] {
        let mut pair = Pair::new();
        pair.state.session.idle.config.dim = Some(Duration::from_millis(1));
        pair.state.session.idle.config.on_battery = 1.;
        let zero = pair.watch(0, 0, true);
        let timed = pair.watch(0, 20, false);
        assert_eq!(pair.events(&zero), [Idled]);
        assert!(pair.events(&timed).is_empty());

        if greeter {
            pair.state.session.greeter = true;
            pair.state.idle_session_lock_changed();
        } else {
            pair.state.session.lock.set_locked(true);
            pair.state.idle_session_lock_changed();
        }
        pair.pump();

        // While locked or in greeter, input and elapsed deadlines emit zero watch events,
        // while built-in idle stages still fire and wake on input.
        pair.evaluate(monotonic_ns() + 100 * NANOS_PER_MILLISECOND);
        assert!(pair.state.session.idle.veil.active());
        assert_eq!(pair.events(&zero), [Idled]);
        assert!(pair.events(&timed).is_empty());

        pair.input();
        pair.pump();
        assert!(!pair.state.session.idle.veil.active());
        assert_eq!(pair.events(&zero), [Idled]);
        assert!(pair.events(&timed).is_empty());

        if !greeter {
            pair.state.session.lock.set_locked(false);
            pair.state.idle_session_lock_changed();
            pair.pump();
            assert_eq!(pair.events(&zero), [Idled, Resumed]);
            pair.evaluate(monotonic_ns() + 100 * NANOS_PER_MILLISECOND);
            assert_eq!(pair.events(&zero), [Idled, Resumed, Idled]);
            assert_eq!(pair.events(&timed), [Idled]);
        }
    }
}

#[stilra_unit::test]
fn per_client_idle_watch_cap_rejects_excess_watches() {
    let mut pair = Pair::new();
    let mut watches = Vec::new();
    for _ in 0..16 {
        watches.push(pair.watch(0, 10_000, false));
    }
    assert_eq!(pair.state.session.idle.watches.len(), 16);

    // Destroying one frees a slot before the cap is exceeded.
    watches.pop().unwrap().object.destroy();
    pair.pump();
    assert_eq!(pair.state.session.idle.watches.len(), 15);
    watches.push(pair.watch(0, 10_000, false));
    assert_eq!(pair.state.session.idle.watches.len(), 16);

    // A 17th live watch from the same client is rejected with a protocol error.
    let err = pair.watch_expect_error(0, 10_000);
    assert!(err, "17th watch must trigger a protocol error");
    assert!(pair.state.session.idle.watches.len() <= 16);
}

#[stilra_unit::test]
fn unconsumed_input_seen_prevents_spurious_zero_timeout_idle() {
    let mut pair = Pair::new();
    let zero = pair.watch(0, 0, false);
    assert_eq!(pair.events(&zero), [Idled]);

    // Wake the 0ms watch with input so its reidle_after_ns is armed 1 ms ahead.
    pair.input();
    pair.pump();
    assert_eq!(pair.events(&zero), [Idled, Resumed]);

    // Simulate continuous coalesced evdev motion where `evdev_quiet` skipped
    // `idle_after_dispatch()`, leaving `input_seen == true` when the idle timer fires.
    let due = monotonic_ns() + 2 * NANOS_PER_MILLISECOND;
    pair.state.note_input();
    assert!(pair.state.session.idle.input_seen);
    pair.evaluate(due);
    assert!(!pair.state.session.idle.input_seen);
    assert_eq!(
        pair.events(&zero),
        [Idled, Resumed],
        "unconsumed input_seen must refresh last_input_ns/reidle_after_ns before idling"
    );

    // Once input stops and the 1 ms reidle window elapses, the watch idles normally.
    pair.evaluate(due + NANOS_PER_MILLISECOND);
    assert_eq!(pair.events(&zero), [Idled, Resumed, Idled]);
}
