//! Lives in `wm_input_base`; its tests need the whole compositor.
#[cfg(feature = "unit-tests")]
pub(crate) use wm_input_base::input::pointer::grab::*;

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    #[stilra_unit::test]
    fn grab_lookup_returns_the_valid_slot_and_cancels_hidden_targets() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let target = state.surfaces[1].obj.clone();
        state.surfaces[1].rect = Some(wm_core::layout::Rect::new(0, 0, 1, 1));
        state.seat.pointer_focus.grab.press(&target, 272);
        assert_eq!(state.cleanup_pointer_grab(), Some(1));
        state.surfaces[1].rect = None;
        assert_eq!(state.cleanup_pointer_grab(), None);
        assert!(state.seat.pointer_focus.grab.target().is_none());
    }
}
