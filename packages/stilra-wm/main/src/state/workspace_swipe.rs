//! Dropping a touchpad workspace swipe that is still in progress.

use crate::state::State;
use crate::state::contracts::SeatPointerGesturesState;
use wm_anim::workspace_swipe::{AnimationWorkspaceSwipeState as _, PreviewEnd};
use wm_seat_model::gestures::Swipe;

impl SeatPointerGesturesState for State {
    #[inline]
    fn cancel_workspace_swipe(&mut self) {
        if matches!(self.seat.handlers.gestures.route, Swipe::Local(..)) {
            self.seat.handlers.gestures.route = Swipe::Idle;
            self.seat.handlers.gestures.device = None;
            self.end_workspace_preview(PreviewEnd::Restore);
        }
    }
}
