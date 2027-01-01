//! What the frame-callback loop keeps between frames: the occlusion cache and the watch on
//! overdue callbacks. No `State`.

use std::cell::{Cell, RefCell};
use stilra_sys::event::Timer;
use wayland_server::backend::ObjectId;

/// Which surfaces get frame callbacks: the hidden ones, and those waiting too long.
#[derive(Default)]
pub struct FrameCallbacks {
    /// Occluded surfaces, kept while nothing they depend on changes.
    pub occlusion: Occlusion,
    pub overdue: Overdue,
}

/// The occluded surfaces of the last frame, keyed by what they depend on.
#[derive(Default)]
pub struct Occlusion {
    pub cached: RefCell<Option<(u64, Vec<u32>)>>,
    /// The buffer `occluded_ids` fills; `recycle` hands it back, so the callback loop
    /// allocates nothing per frame.
    pub scratch: Cell<Vec<u32>>,
    /// Full commits applied so far: any of them may change a surface's cover.
    pub commits: u64,
}

#[derive(Default)]
pub struct Overdue {
    pub timer: Option<Timer>,
    pub armed: bool,
    /// The oldest unanswered callback of each waiting surface when the timer was armed.
    pub waiting: Vec<(u32, ObjectId)>,
    /// Another session has the display.
    pub away: bool,
}

impl Occlusion {
    /// Return an `occluded_ids` result for reuse by the next call.
    #[inline]
    pub fn recycle(&self, ids: Vec<u32>) {
        self.scratch.set(ids);
    }
}
