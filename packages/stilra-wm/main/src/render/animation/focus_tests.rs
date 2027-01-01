use crate::handlers::shell::foreign_toplevel::requests::ForeignRequestState as _;
use crate::render::animation::advance::AnimationAdvanceState as _;
use crate::render::animation::indicator::AnimationIndicatorState as _;
use crate::state::State;
use crate::testing::PassHarness;
use crate::window_management::arrange::ArrangeState as _;
use crate::window_management::indicator::IndicatorArrangeState as _;
use crate::window_management::window::WindowSurface as _;
use wm_core::config::Animations as Settings;
use wm_core::config::{FocusIndicator, IndicatorStyle, Outline};
use wm_state::anim::FIRST_STEP_NS;

fn with_pair(style: IndicatorStyle, run: impl FnOnce(&mut State, u32, u32)) {
    let (harness, _client) = PassHarness::focus_pair();
    let [a, b] = [harness.surface_id(0), harness.surface_id(1)];
    let (_display, mut state) = harness.into_parts();
    state.model.focus(a);
    state.configure_indicator(FocusIndicator {
        style,
        ..Default::default()
    });
    state.arrange();
    for surface in &mut state.surfaces {
        surface.set_outline(Outline {
            active: [255, 0, 0, 255],
            inactive: [0, 0, 0, 255],
        });
    }
    state.render.anim.settings = Settings::default();
    state.dirty.clear();
    assert!(!state.indicator_visible());
    run(&mut state, a, b);
}

fn level(state: &State, id: u32) -> u8 {
    let window = state.surfaces.iter().find(|s| s.id == id).unwrap();
    if window.decoration.indicator.handle {
        window.decoration.indicator.handle_color[3]
    } else {
        window.decoration.border_color[0]
    }
}

#[stilra_unit::test]
fn fresh_focus_fades_in_without_pointer_motion_and_transfers_on_reversal() {
    for style in [IndicatorStyle::Handle, IndicatorStyle::Outline] {
        with_pair(style, |state, a, b| {
            state.pointer_focus(b);
            assert!(state.arrange_focus_only(Some(a), b));
            let start = state.render.anim.fades[0].clock.start;
            state.animate(start + FIRST_STEP_NS);
            let first = level(state, b);
            assert!((1..80).contains(&first), "fresh mark {first}");
            state.arrange();
            assert_eq!(state.render.anim.fades[0].clock.start, start);
            state.dirty.clear();
            state.animate(start + 60_000_000);
            let mid = level(state, b);
            assert!(first < mid && mid < 255);
            assert!(!state.dirty.is_empty());

            state.focus_by_keyboard();
            state.model.focus(a);
            state.arrange();
            let reverse = state.render.anim.fades[0].clock.start;
            state.animate(reverse + FIRST_STEP_NS);
            assert!(level(state, a) > level(state, b));
            state.animate(reverse + 150_000_000);
            assert_eq!((level(state, a), level(state, b)), (255, 0));
            assert!(!state.render.anim.active());
        });
    }
}

#[stilra_unit::test]
fn panel_activation_marks_real_changes_without_leaking_the_pointer_cause() {
    with_pair(IndicatorStyle::Handle, |state, a, b| {
        state.panel_activate(a);
        assert!(!state.indicator_visible());
        state.activate_toplevel(b);
        assert!(!state.indicator_visible());
        state.panel_activate(a);
        assert!(state.indicator_visible());
        assert_eq!(state.model.current(), Some(a));
    });
}

#[stilra_unit::test]
fn first_decorated_frame_under_held_mod_uses_the_focus_transition() {
    with_pair(IndicatorStyle::Handle, |state, _, b| {
        state.indicator_modifiers(state.seat.binding_mod);
        assert!(state.indicator_visible());
        // Before its first arrangement a newly mapped window has no tile or border.
        let incoming = state.surfaces.iter_mut().find(|s| s.id == b).unwrap();
        incoming.decoration.border = false;
        incoming.rect = None;
        incoming.decoration.indicator.marked = false;
        state.model.focus(b);
        state.arrange();
        let start = state
            .render
            .anim
            .fades
            .iter()
            .find(|fade| fade.id == b)
            .unwrap()
            .clock
            .start;
        state.animate(start + FIRST_STEP_NS);
        assert!((1..80).contains(&level(state, b)));
        state.animate(start + 150_000_000);
        assert_eq!(level(state, b), 255);
        state.indicator_modifiers(0);
        state.animate(start + 1_000_000_000);
        assert_eq!(level(state, b), 0);
        assert!(!state.render.anim.active());
    });
}

#[stilra_unit::test]
fn direction_during_mod_reveal_tracks_the_displayed_mark() {
    for style in [IndicatorStyle::Handle, IndicatorStyle::Outline] {
        for painted in [false, true] {
            with_pair(style, |state, a, b| {
                state.indicator_modifiers(state.seat.binding_mod);
                if painted {
                    let start = state.render.anim.fades[0].clock.start;
                    state.animate(start + FIRST_STEP_NS);
                }
                state.focus_by_keyboard();
                state.model.focus(b);
                state.arrange();
                let start = state.render.anim.fades[0].clock.start;
                state.animate(start + FIRST_STEP_NS);
                let first = level(state, b);
                assert!((1..80).contains(&first), "keyboard reveal {first}");
                assert!(first > level(state, a));
                state.animate(start + 150_000_000);
                assert_eq!((level(state, b), level(state, a)), (255, 0));
                assert!(!state.render.anim.active());
            });
        }
    }
}

#[stilra_unit::test]
fn transfer_beats_a_pending_partial_or_cancelled_hide() {
    for style in [IndicatorStyle::Handle, IndicatorStyle::Outline] {
        for (elapsed, repress) in [(0, false), (60_000_000, false), (0, true)] {
            with_pair(style, |state, a, b| {
                state.indicator_modifiers(state.seat.binding_mod);
                let start = state.render.anim.fades[0].clock.start;
                state.animate(start + 150_000_000);
                assert_eq!(level(state, a), 255);
                state.indicator_modifiers(0);
                if elapsed > 0 {
                    let hide = state.render.anim.fades[0].clock.start;
                    state.animate(hide + elapsed);
                }
                if repress {
                    state.indicator_modifiers(state.seat.binding_mod);
                    assert!(!state.render.anim.active());
                }
                state.pointer_focus(b);
                assert!(state.arrange_focus_only(Some(a), b));
                let transfer = state.render.anim.fades[0].clock.start;
                state.animate(transfer + FIRST_STEP_NS);
                assert!(level(state, b) > level(state, a));
                state.animate(transfer + 150_000_000);
                assert_eq!((level(state, b), level(state, a)), (255, 0));
                assert!(!state.render.anim.active());
            });
        }
    }
}

#[stilra_unit::test]
fn reveal_after_the_last_mark_disappeared_has_no_competing_contrast() {
    with_pair(IndicatorStyle::Handle, |state, a, b| {
        // A closed surface leaves no fade to sample the last mark down to zero.
        state.render.anim.indicator.strength = 1.0;
        assert!(state.render.anim.fades.is_empty());
        state.pointer_focus(b);
        assert!(state.arrange_focus_only(Some(a), b));
        let start = state.render.anim.fades[0].clock.start;
        state.animate(start + FIRST_STEP_NS);
        assert!((1..80).contains(&level(state, b)));
    });
}
