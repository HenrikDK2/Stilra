//! A double-buffered surface value set by a protocol object: requests fill
//! `pending`, and the surface's commit makes it current. Subsurfaces keep it
//! in `cached` until their parent applies the cache, like their buffer.
//!
//! ```ignore
//! let mut opacity = Staged::new(u32::MAX);
//! opacity.pending = Some(0);
//! if let Some(value) = opacity.commit_slot(false).take() {
//!     opacity.apply(value);
//! }
//! ```

pub struct Staged<T> {
    claimed: bool,
    pub pending: Option<T>,
    pub cached: Option<T>,
    current: T,
}

impl<T: Copy + PartialEq> Staged<T> {
    pub fn new(initial: T) -> Self {
        Self {
            claimed: false,
            pending: None,
            cached: None,
            current: initial,
        }
    }

    /// False when a protocol object already owns the value.
    pub fn claim(&mut self) -> bool {
        !std::mem::replace(&mut self.claimed, true)
    }

    /// Frees the value for a new object and sets `reset` on the next commit.
    pub fn release(&mut self, reset: T) {
        self.claimed = false;
        self.pending = Some(reset);
    }

    /// Same commit boundaries as the buffer: subsurfaces wait in the cache slot.
    pub fn commit_slot(&mut self, subsurface: bool) -> &mut Option<T> {
        if subsurface {
            &mut self.cached
        } else {
            &mut self.pending
        }
    }

    /// Makes a taken slot the current value; true when it changed.
    pub fn apply(&mut self, value: T) -> bool {
        std::mem::replace(&mut self.current, value) != value
    }

    pub fn current(&self) -> T {
        self.current
    }
}
