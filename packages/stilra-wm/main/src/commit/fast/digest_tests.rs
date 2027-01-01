//! Lives in `wm_commit_shm`; its test needs the whole compositor.

#[cfg(feature = "unit-tests")]
mod tests {
    use crate::commit::{apply::ApplyStateOps as _, fast::FastStateOps as _};
    use wm_commit_shm::digest::FastDigestStateOps as _;
    use wm_core::layout::Rect;

    #[stilra_unit::test]
    fn callback_prediction_matches_full_finish_and_observes_other_damage() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let obj = state.surfaces[1].obj.clone();
        state.surfaces[1].frames.committed = 0;
        let expected = state.commit_digest(&obj, true);
        assert_ne!(expected, state.commit_digest(&obj, false));
        state.commit_callbacks(1);
        assert_eq!(expected, state.commit_digest(&obj, false));

        state.surfaces[1].frames.committed = 0;
        state.verify_callbacks_only(&obj, |state| state.apply_commit(1));
        state.surfaces[0].damage.add(Rect::new(0, 0, 2, 1));
        assert_ne!(expected, state.commit_digest(&obj, false));
    }
}
