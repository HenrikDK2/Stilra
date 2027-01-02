//! Lives in `wm_input_base`; its tests need the whole compositor.
pub(crate) use wm_input_base::input::pointer::coalesce::*;

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use crate::input::pointer::grab::PointerGrabState as _;
    use crate::state::State;
    use stilra_sys::time::monotonic_ns;
    use wm_seat_model::coalesce::Held;

    #[stilra_unit::test]
    fn leaving_flushes_the_old_position_and_starts_a_fresh_interval() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let old = state.surfaces[0].obj.clone();
        let next = state.surfaces[1].obj.clone();
        state.pointer.hover.over = Some(old.clone());
        state.pointer.motion.held = Some(Held {
            surface: old,
            time: 1,
            local: (4.0, 5.0),
            dispatch_ns: 0,
        });
        state.pointer_leave();
        assert!(state.pointer.motion.held.is_none());
        assert_eq!(state.pointer.motion.sent_ns, 0);
        state.pointer.hover.over = Some(next.clone());
        state.deliver_motion(next, 2, (6.0, 7.0), 0);
        assert!(state.pointer.motion.held.is_none());
        assert_ne!(state.pointer.motion.sent_ns, 0);
    }

    #[stilra_unit::test]
    fn client_batch_only_arms_a_surviving_motion_deadline() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let surface = state.surfaces[0].obj.clone();
        state.pointer.hover.over = Some(surface.clone());
        let motion = |state: &mut State, time| {
            state.pointer.motion.sent_ns = monotonic_ns() + 1_000_000_000;
            state.deliver_motion(surface.clone(), time, (4., 5.), 0);
        };

        state.batch_motion(|state| {
            motion(state, 1);
            state.flush_motion();
        });
        assert!(state.pointer.motion.timer.is_none());
        assert!(state.pointer.motion.held.is_none());

        // A missing frame still needs the original timer, even on a dispatch error.
        let result = state.batch_motion(|state| {
            motion(state, 2);
            let deadline = state.pointer.motion.deferred;
            motion(state, 3);
            assert_eq!(state.pointer.motion.deferred, deadline);
            Err::<(), _>(std::io::ErrorKind::Interrupted)
        });
        assert!(result.is_err());
        assert!(state.pointer.motion.deferred.is_none());
        assert!(state.pointer.motion.armed);
        assert_eq!(state.pointer.motion.held.as_ref().unwrap().time, 3);

        state.batch_motion(|state| {
            motion(state, 4);
            assert_eq!(state.pointer.motion.deferred, Some(0));
            state.flush_motion();
        });
        assert!(!state.pointer.motion.armed);
        motion(&mut state, 5);
        assert!(state.pointer.motion.armed);
    }
}
