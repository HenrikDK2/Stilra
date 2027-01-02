use super::test_client::Event::{Idled, Resumed};
use super::test_client::Pair;
use std::time::Duration;
use stilra_sys::time::monotonic_ns;
use wayland_protocols_wlr::output_power_management::v1::client::zwlr_output_power_v1::Mode;
use wayland_server::Resource;
use wm_idle::evaluate::IdleEvaluateState as _;
use wm_seat_model::idle::NANOS_PER_MILLISECOND;
use wm_session::idle::stage::Stage;

#[stilra_unit::test]
fn batched_inhibitor_creation_resumes_only_inhibitor_aware_notifications() {
    let mut pair = Pair::new();
    let surface = pair.surface(0, true);
    let normal = pair.watch(0, 0, false);
    let input_only = pair.watch(0, 0, true);
    assert_eq!(pair.events(&normal), [Idled]);
    assert_eq!(pair.events(&input_only), [Idled]);
    let last_input = pair.state.session.idle.last_input_ns;

    let _inhibitor = pair.queue_inhibit(0, &surface);
    let fresh = pair.watch(0, 1_000, false);
    pair.pump();
    assert_eq!(pair.events(&normal), [Idled, Resumed]);
    assert_eq!(pair.events(&input_only), [Idled]);
    assert!(pair.events(&fresh).is_empty());
    assert!(pair.state.session.idle.was_inhibited);
    assert!(!pair.state.session.idle.fired.contains(&true));
    assert_eq!(pair.state.session.idle.last_input_ns, last_input);
}

#[stilra_unit::test]
fn manual_output_power_does_not_make_an_inhibitor_late() {
    let mut pair = Pair::new();
    let surface = pair.surface(0, true);
    let power = pair.power(0);
    power.set_mode(Mode::Off);
    pair.pump();
    assert_eq!(pair.power_modes(0), [Mode::On, Mode::Off]);
    assert!(!pair.state.session.idle.fired.contains(&true));
    let _inhibitor = pair.inhibit(0, &surface);
    assert!(pair.state.session.idle.was_inhibited);
    assert!(pair.state.session.idle.outputs_off.is_empty());
    assert_eq!(pair.power_modes(0), [Mode::On, Mode::Off, Mode::On]);
}

#[stilra_unit::test]
fn late_visible_inhibitors_preserve_physical_idle_until_input() {
    for stage in [Stage::Dim, Stage::ScreenOff] {
        for batched in [false, true] {
            let mut pair = Pair::new();
            let surface = pair.surface(0, true);
            let normal = pair.watch(0, 0, false);
            let _power = pair.power(1);
            enter_stage(&mut pair, stage);
            let last_input = pair.state.session.idle.last_input_ns;

            let _inhibitor = pair.queue_inhibit(0, &surface);
            if batched {
                let _fresh = pair.watch(0, 1_000, false);
            } else {
                pair.pump();
            }
            pair.pump();
            assert_stage(&pair, stage, true);
            assert!(!pair.state.session.idle.was_inhibited);
            assert_eq!(pair.events(&normal), [Idled]);
            assert_eq!(pair.state.session.idle.last_input_ns, last_input);
            let modes = match stage {
                Stage::ScreenOff => vec![Mode::On, Mode::Off],
                _ => vec![Mode::On],
            };
            assert_eq!(pair.power_modes(1), modes);

            pair.input();
            pair.pump();
            assert_stage(&pair, stage, false);
            assert!(pair.state.session.idle.was_inhibited);
            assert_eq!(pair.events(&normal), [Idled, Resumed]);
            pair.evaluate(monotonic_ns() + 2 * NANOS_PER_MILLISECOND);
            assert_stage(&pair, stage, false);
            if matches!(stage, Stage::ScreenOff) {
                assert_eq!(pair.power_modes(1), [Mode::On, Mode::Off, Mode::On]);
            }
        }
    }
}

#[stilra_unit::test]
fn hidden_inhibitors_created_while_awake_keep_their_eligibility() {
    let mut pair = Pair::new();
    let surface = pair.surface(0, false);
    let _inhibitor = pair.inhibit(0, &surface);
    enter_stage(&mut pair, Stage::Dim);
    pair.visible(&surface, true);
    assert!(pair.state.session.idle.was_inhibited);
    assert_stage(&pair, Stage::Dim, false);
}

#[stilra_unit::test]
fn hidden_inhibitors_created_after_idle_wait_across_visibility_changes() {
    let mut pair = Pair::new();
    let surface = pair.surface(0, false);
    enter_stage(&mut pair, Stage::Dim);
    let _inhibitor = pair.inhibit(0, &surface);
    for visible in [true, false, true] {
        pair.visible(&surface, visible);
        assert_stage(&pair, Stage::Dim, true);
        assert!(!pair.state.session.idle.was_inhibited);
    }
    pair.input();
    assert!(pair.state.session.idle.was_inhibited);
    assert_stage(&pair, Stage::Dim, false);
}

#[stilra_unit::test]
fn independent_inhibitors_wake_after_physical_idle() {
    for policy in [Policy::Portal, Policy::ScreenSaver, Policy::Fullscreen] {
        independent_wake(policy, false);
    }
}

#[stilra_unit::test]
fn direct_policy_evaluation_delivers_inhibition_entry_once() {
    for policy in [Policy::Portal, Policy::ScreenSaver, Policy::Fullscreen] {
        independent_wake(policy, true);
    }
}

#[stilra_unit::test]
fn inhibitor_release_restarts_deadlines_and_preserves_event_alternation() {
    let mut pair = Pair::new();
    let surface = pair.surface(0, true);
    let timeout = 20;
    let normal = pair.watch(0, timeout, false);
    let input_only = pair.watch(0, timeout, true);
    pair.expire();
    if pair.events(&input_only).is_empty() {
        pair.expire();
    }
    assert_eq!(pair.events(&normal), [Idled]);
    assert_eq!(pair.events(&input_only), [Idled]);
    let last_input = pair.state.session.idle.last_input_ns;
    let inhibitor = pair.inhibit(0, &surface);
    pair.pump();
    assert_eq!(pair.events(&normal), [Idled, Resumed]);
    assert_eq!(pair.events(&input_only), [Idled]);

    let before = monotonic_ns();
    inhibitor.destroy();
    pair.pump();
    let after = monotonic_ns();
    let timeout_ns = u64::from(timeout) * NANOS_PER_MILLISECOND;
    pair.evaluate(before + timeout_ns - 1);
    assert_eq!(pair.events(&normal), [Idled, Resumed]);
    pair.evaluate(after + timeout_ns);
    pair.evaluate(after + timeout_ns + 1);
    assert_eq!(pair.events(&normal), [Idled, Resumed, Idled]);
    assert_eq!(pair.events(&input_only), [Idled]);
    assert_eq!(pair.state.session.idle.last_input_ns, last_input);
}

fn enter_stage(pair: &mut Pair, stage: Stage) {
    let timeout = Some(Duration::from_millis(1));
    match stage {
        Stage::Dim => pair.state.session.idle.config.dim = timeout,
        Stage::ScreenOff => pair.state.session.idle.config.screen_off = timeout,
        _ => unreachable!("these tests never invoke lock or suspend"),
    }
    pair.state.session.idle.last_input_ns =
        monotonic_ns().saturating_sub(2 * NANOS_PER_MILLISECOND);
    pair.evaluate(monotonic_ns());
    assert_stage(pair, stage, true);
}

fn assert_stage(pair: &Pair, stage: Stage, active: bool) {
    assert_eq!(pair.state.session.idle.fired[stage.index()], active);
    match stage {
        Stage::Dim => assert_eq!(pair.state.session.idle.veil.active(), active),
        Stage::ScreenOff => assert_eq!(!pair.state.session.idle.outputs_off.is_empty(), active),
        _ => unreachable!("these tests never invoke lock or suspend"),
    }
}

#[derive(Clone, Copy, Debug)]
enum Policy {
    Portal,
    ScreenSaver,
    Fullscreen,
}

impl Policy {
    fn set(self, pair: &mut Pair, enabled: bool) {
        let surface = pair.state.surfaces.last().unwrap();
        match self {
            Self::Portal => {
                let key = (surface.obj.id(), "idle-test".into());
                if enabled {
                    pair.state.session.idle.portal_inhibits.insert(key);
                } else {
                    pair.state.session.idle.portal_inhibits.remove(&key);
                }
            }
            Self::ScreenSaver => pair.state.session.idle.screensaver_inhibited = enabled,
            Self::Fullscreen => {
                if enabled {
                    pair.state
                        .model
                        .insert_with_geometry(surface.id, None, None);
                }
                pair.state.model.set_fullscreen(surface.id, enabled);
                pair.state.session.idle.config.inhibit_fullscreen = true;
            }
        }
    }
}

fn independent_wake(policy: Policy, direct: bool) {
    let mut pair = Pair::new();
    let hidden = pair.surface(0, false);
    let _visible = pair.surface(0, true);
    let normal = pair.watch(0, 0, false);
    let input_only = pair.watch(0, 0, true);
    enter_stage(&mut pair, Stage::Dim);
    let _late = pair.inhibit(0, &hidden);
    assert_stage(&pair, Stage::Dim, true);

    policy.set(&mut pair, true);
    if direct {
        pair.state.idle_configure(pair.state.session.idle.config);
    }
    pair.pump();
    pair.pump();
    assert!(pair.state.session.idle.was_inhibited, "{policy:?}");
    assert_stage(&pair, Stage::Dim, false);
    assert_eq!(pair.events(&normal), [Idled, Resumed]);
    assert_eq!(pair.events(&input_only), [Idled]);

    policy.set(&mut pair, false);
    pair.pump();
    assert!(!pair.state.session.idle.was_inhibited);
    pair.visible(&hidden, true);
    assert!(pair.state.session.idle.was_inhibited, "{policy:?}");
    assert_eq!(pair.events(&normal), [Idled, Resumed, Idled, Resumed]);
    assert_eq!(pair.events(&input_only), [Idled]);
}

#[stilra_unit::test]
fn fullscreen_inhibition_follows_placement_across_multiple_windows() {
    let mut pair = Pair::new();
    let first = pair.surface(0, false);
    Policy::Fullscreen.set(&mut pair, true);
    let second = pair.surface(1, true);
    assert!(!pair.state.session.idle.was_inhibited);

    Policy::Fullscreen.set(&mut pair, true);
    pair.pump();
    assert!(pair.state.session.idle.was_inhibited);
    pair.visible(&second, false);
    assert!(!pair.state.session.idle.was_inhibited);
    pair.visible(&first, true);
    assert!(pair.state.session.idle.was_inhibited);

    Policy::Fullscreen.set(&mut pair, false);
    pair.pump();
    assert!(pair.state.session.idle.was_inhibited);
    pair.visible(&first, false);
    assert!(!pair.state.session.idle.was_inhibited);
}

#[stilra_unit::test]
fn active_inhibitor_surface_index_deduplicates_and_tracks_lifecycle() {
    let mut pair = Pair::new();
    let hidden = pair.surface(0, false);
    let mut held = Vec::new();
    for _ in 0..16 {
        held.push(pair.queue_inhibit(0, &hidden));
    }
    pair.pump();
    assert_eq!(pair.state.session.idle.inhibitors.len(), 16);
    assert_eq!(pair.state.session.idle.active_inhibitor_surfaces.len(), 1);
    assert!(!pair.state.session.idle.was_inhibited);

    pair.visible(&hidden, true);
    assert!(pair.state.session.idle.was_inhibited);

    for inhibitor in held.drain(..15) {
        inhibitor.destroy();
    }
    pair.pump();
    assert_eq!(pair.state.session.idle.active_inhibitor_surfaces.len(), 1);
    assert!(pair.state.session.idle.was_inhibited);

    held.pop().unwrap().destroy();
    pair.pump();
    assert!(pair.state.session.idle.active_inhibitor_surfaces.is_empty());
    assert!(!pair.state.session.idle.was_inhibited);
}
