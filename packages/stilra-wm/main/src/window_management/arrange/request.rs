//! The arrange requests `input` makes through `state::contracts`.

use crate::state::State;
use crate::state::contracts::ArrangeRequestState;
use crate::window_management::arrange::ArrangeState as _;

impl ArrangeRequestState for State {
    #[inline]
    fn request_arrange(&mut self) {
        self.arrange();
    }

    #[inline]
    fn request_focus_arrange(&mut self, old: Option<u32>, new: u32) -> bool {
        self.arrange_focus_only(old, new)
    }
}
