//! [`CommitHooks`] of the running window manager: its window and pointer operations.

use wm_commit_apply::CommitHooks;
use wm_input_ops::pointer::motion::PointerMotionState as _;
use wm_state::State;
use wm_window_ops::arrange::ArrangeState as _;
use wm_window_ops::lifecycle::LifecycleState as _;

pub struct WindowManager;

impl CommitHooks for WindowManager {
    #[inline]
    fn unmap_surface(state: &mut State, index: usize) -> bool {
        state.unmap_surface(index)
    }

    #[inline]
    fn arrange_after_hint(state: &mut State) {
        state.arrange_after_hint();
    }

    #[inline]
    fn arrange_after_commit(state: &mut State, mapped_layer: Option<bool>) {
        state.arrange_after_commit(mapped_layer);
    }

    #[inline]
    fn layer_pointer_mapped(state: &mut State, exclusive: bool) {
        state.layer_pointer_mapped(exclusive);
    }
}
