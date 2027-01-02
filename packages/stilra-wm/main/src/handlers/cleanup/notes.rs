//! What request handlers record for the next cleanup pass.

use crate::state::State;

/// Notes a request or destroy callback leaves for the cleanup pass.
pub trait LifecycleNotes {
    fn note_resource_loss(&mut self);
    fn note_callback_request(&mut self);
}

impl LifecycleNotes for State {
    #[inline]
    fn note_resource_loss(&mut self) {
        self.cleanup.destroyed = true;
    }

    #[inline]
    fn note_callback_request(&mut self) {
        self.cleanup.callback_requests += 1;
    }
}
