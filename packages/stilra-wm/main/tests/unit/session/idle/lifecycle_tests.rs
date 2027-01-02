use super::test_client::Event::Idled;
use super::test_client::Pair;
use stilra_sys::time::monotonic_ns;
use wayland_protocols_wlr::output_power_management::v1::client::zwlr_output_power_v1::Mode;

#[stilra_unit::test]
fn quiet_hidden_inhibitor_and_power_observer_teardown_is_pruned() {
    for disconnect in [false, true] {
        let mut pair = Pair::new();
        let surface = pair.surface(0, false);
        let inhibitor = pair.inhibit(0, &surface);
        let power = pair.power(0);
        assert_eq!(pair.power_modes(0), [Mode::On]);
        assert!(!pair.state.session.idle.was_inhibited);
        assert!(pair.state.session.idle.deadline.is_none());
        if disconnect {
            pair.disconnect(0);
        } else {
            inhibitor.destroy();
            power.destroy();
            pair.pump();
        }
        assert_eq!(
            (
                pair.state.session.idle.inhibitors.len(),
                pair.state.session.idle.power_objects.len(),
            ),
            (0, 0),
        );
        assert!(pair.state.session.idle.outputs_off.is_empty());
    }
}

#[stilra_unit::test]
fn a_dead_inhibited_watch_is_pruned_without_a_deadline() {
    for disconnect in [false, true] {
        let mut pair = Pair::new();
        let surface = pair.surface(1, true);
        let _inhibitor = pair.inhibit(1, &surface);
        let watch = pair.watch(0, 1_000, false);
        assert!(pair.state.session.idle.was_inhibited);
        assert!(pair.state.session.idle.deadline.is_none());
        assert!(pair.events(&watch).is_empty());
        if disconnect {
            pair.disconnect(0);
        } else {
            watch.object.destroy();
            pair.pump();
        }
        assert!(pair.state.session.idle.watches.is_empty());
        assert_eq!(pair.state.session.idle.inhibitors.len(), 1);
        assert!(pair.state.session.idle.was_inhibited);
        assert!(pair.state.session.idle.deadline.is_none());
    }
}

#[stilra_unit::test]
fn live_hidden_inhibitors_survive_cleanup_and_regain_effect() {
    let mut pair = Pair::new();
    let surface = pair.surface(0, false);
    let _inhibitor = pair.inhibit(0, &surface);
    pair.pump();
    assert_eq!(pair.state.session.idle.inhibitors.len(), 1);
    assert!(!pair.state.session.idle.was_inhibited);
    pair.visible(&surface, true);
    assert!(pair.state.session.idle.was_inhibited);
    pair.visible(&surface, false);
    assert!(!pair.state.session.idle.was_inhibited);
    pair.pump();
    assert_eq!(pair.state.session.idle.inhibitors.len(), 1);
}

#[stilra_unit::test]
fn removing_the_earliest_watch_keeps_the_survivors_wakeup() {
    let mut pair = Pair::new();
    let last_input = monotonic_ns();
    pair.state.session.idle.last_input_ns = last_input;
    let first = pair.watch(0, 10, false);
    let survivor = pair.watch(0, 100, true);
    first.object.destroy();
    pair.pump();
    assert_eq!(pair.state.session.idle.watches.len(), 1);
    assert_eq!(pair.state.session.idle.last_input_ns, last_input);
    assert!(pair.events(&survivor).is_empty());
    // The old earlier wake may remain armed. It must recheck the surviving deadline.
    pair.expire();
    if pair.events(&survivor).is_empty() {
        pair.expire();
    }
    assert_eq!(pair.events(&survivor), [Idled]);
}
