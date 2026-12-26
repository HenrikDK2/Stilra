//! A capped wait for the artwork of an app's first frame, so built-in glyphs never flash
//! before the icon theme replaces them.

/// The longest a first frame waits for artwork, counted from the latest request.
pub const FIRST_FRAME_LIMIT_NS: u64 = 100_000_000;

/// Counts artwork requested for the first frame and when to stop waiting for it.
///
/// ```
/// use stilra_icons_themes::Hold;
///
/// let mut hold = Hold::default();
/// hold.request(0);
/// assert!(!hold.ready(1));
/// hold.arrived();
/// assert!(hold.ready(1));
/// ```
#[derive(Default)]
pub struct Hold {
    pending: u32,
    due: u64,
}

impl Hold {
    /// Counts one request made at `now` (monotonic nanoseconds).
    pub fn request(&mut self, now: u64) {
        self.pending += 1;
        self.due = now + FIRST_FRAME_LIMIT_NS;
    }

    /// Counts one reply; extra replies are ignored.
    pub fn arrived(&mut self) {
        self.pending = self.pending.saturating_sub(1);
    }

    /// Whether the first frame may be painted: nothing is pending or the limit passed.
    pub fn ready(&self, now: u64) -> bool {
        self.pending == 0 || now >= self.due
    }

    /// When to wake to stop waiting, while the frame is still held.
    pub fn due(&self, now: u64) -> Option<u64> {
        (!self.ready(now)).then_some(self.due)
    }
}
