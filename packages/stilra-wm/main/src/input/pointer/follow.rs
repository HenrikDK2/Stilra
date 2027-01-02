//! Lives in `wm_compose`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_compose::pointer_follow::PointerFollowStateParent;
pub(crate) use wm_compose::pointer_follow::{FOCUS_DWELL_TOKEN, PointerFollowState};

#[cfg(feature = "unit-tests")]
mod tests {
    use crate::input::ownership::OwnershipState as _;
    use crate::input::pointer::follow::{PointerFollowState as _, PointerFollowStateParent as _};
    use crate::output::outputs::add_outputs;
    use crate::state::contracts::ArrangeRequestState as _;
    use crate::window_management::arrange::hooks::tests::{calls, recorded};

    use crate::output::output_size::sync_output_monitors;

    use crate::output::outputs::output_at;

    #[stilra_unit::test]
    fn leaving_windows_clears_an_armed_hover_before_a_flush() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        state.seat.pointer_focus.follows_mouse = true;
        let id = state.surfaces[0].id;
        state.focus_hovered(Some(id));
        assert_eq!(state.pointer.motion.hover_focus.pending, Some(id));
        state.focus_hovered(None);
        assert!(state.pointer.motion.hover_focus.pending.is_none());
    }

    #[stilra_unit::test]
    fn crossing_outputs_respects_focus_policy_and_button_grab() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        add_outputs(&mut state, 1);
        state.outputs[1].canvas.x = state.outputs[0].canvas.w;
        sync_output_monitors(&mut state);
        let position = (state.outputs[1].canvas.x as f64 + 1.0, 1.0);
        state.pointer.hover.position = position;
        assert_eq!(output_at(&state, position), 1);
        state.seat.pointer_focus.follows_mouse = false;
        state.follow_output(position);
        assert_eq!(state.model.focused_monitor(), 0);
        state.seat.pointer_focus.follows_mouse = true;
        state.seat.pointer_focus.buttons_held = 1;
        state.follow_output(position);
        assert_eq!(state.model.focused_monitor(), 0);
        state.seat.pointer_focus.buttons_held = 0;
        state.follow_output(position);
        assert_eq!(state.model.focused_monitor(), 1);
    }

    #[stilra_unit::test]
    fn motion_inside_a_pending_target_does_not_restart_the_dwell() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        state.seat.pointer_focus.follows_mouse = true;
        let [a, b] = [state.surfaces[0].id, state.surfaces[1].id];
        for id in [a, b] {
            state.model.insert_with_geometry(id, None, None);
        }
        state.surfaces[1].mapped = true;
        state.model.focus(a);
        state.focus_hovered(Some(b));
        // A final sample arrived in the same dispatch as the due timer.
        state.pointer.motion.hover_focus.deadline_ns = 0;
        state.focus_hovered(Some(b));
        state.hover_focus_timer_fired();
        assert_eq!(state.model.current(), Some(b));
        assert!(state.pointer.motion.hover_focus.pending.is_none());
        assert!(!state.pointer.motion.hover_focus.armed);
    }

    #[stilra_unit::test]
    fn hover_focus_debounces_sweeps_and_flushes_immediately_on_input() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let a = state.surfaces[0].id;
        let b = state.surfaces[1].id;
        state.surfaces[0].mapped = true;
        state.surfaces[1].mapped = true;
        state.model.insert_with_geometry(a, None, None);
        state.model.insert_with_geometry(b, None, None);
        state.model.focus(a);
        state.request_arrange();
        state.dirty.clear();
        state.seat.pointer_focus.follows_mouse = true;

        // Rapid sweep onto B and back to A before dwell expires leaves focus on A
        // and does not dirty the scene (cursor-plane-only remains eligible).
        state.focus_hovered(Some(b));
        assert_eq!(state.model.current(), Some(a));
        assert_eq!(state.pointer.motion.hover_focus.pending, Some(b));
        assert!(state.dirty.is_empty());

        state.focus_hovered(Some(a));
        assert_eq!(state.model.current(), Some(a));
        assert_eq!(state.pointer.motion.hover_focus.pending, None);
        assert!(state.dirty.is_empty());

        // Hovering B and immediately flushing (as on click/key/scroll) switches focus to B.
        state.focus_hovered(Some(b));
        assert_eq!(state.model.current(), Some(a));
        state.flush_hover_focus();
        assert_eq!(state.model.current(), Some(b));
        assert_eq!(state.pointer.motion.hover_focus.pending, None);

        // Routed pointer button press also flushes pending hover-focus immediately.
        state.focus_hovered(Some(a));
        assert_eq!(state.model.current(), Some(b));
        state.source_button(
            (
                1,
                272,
                wayland_server::protocol::wl_pointer::ButtonState::Pressed,
            ),
            crate::input::ownership::Source::Routed(0),
            None,
        );
        assert_eq!(state.model.current(), Some(a));
        assert_eq!(state.pointer.motion.hover_focus.pending, None);

        // When old focus is floating, arrange_focus_only must bail out to full arrange().
        state
            .model
            .set_float(a, true, wm_core::layout::Rect::new(10, 10, 200, 200));
        state.request_arrange();
        assert!(!state.request_focus_arrange(Some(a), b));
    }

    #[stilra_unit::test]
    fn output_focus_change_arranges() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        add_outputs(&mut state, 1);
        state.outputs[1].canvas.x = state.outputs[0].canvas.w;
        sync_output_monitors(&mut state);
        state.seat.pointer_focus.follows_mouse = true;
        recorded(&mut state);

        state.follow_output((state.outputs[1].canvas.x as f64 + 1.0, 1.0));

        assert_eq!(calls(), ["full"]);
    }

    #[stilra_unit::test]
    fn hover_focus_change_tries_the_focus_update_then_arranges() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let [a, b] = [state.surfaces[0].id, state.surfaces[1].id];

        for (surface, id) in [a, b].into_iter().enumerate() {
            state.surfaces[surface].mapped = true;
            state.model.insert_with_geometry(id, None, None);
        }

        state.model.focus(a);
        state.seat.pointer_focus.follows_mouse = true;
        recorded(&mut state);

        state.focus_hovered(Some(b));
        state.flush_hover_focus();

        assert_eq!(calls(), ["focus", "full"]);
    }
}
