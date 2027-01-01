//! Whether a toplevel still owes a buffer for its latest configured size.
//!
//! Layout never waits for the client: a retiled window shows its last buffer in
//! the new tile at once, and the renderer pads it there until the client acks the
//! configure carrying the new size (or a later one) and commits.

#[derive(Clone, Copy, Default)]
pub struct SizeSync {
    /// Latest configure sent since the size changed; `None` when nothing is owed.
    serial: Option<u32>,
    acked: bool,
}

impl SizeSync {
    /// A configure went out with `serial`. A pending size stays owed through
    /// later configures, and only their latest serial answers it.
    #[inline]
    pub fn configured(&mut self, size_changed: bool, serial: u32) {
        if size_changed || self.serial.is_some() {
            self.serial = Some(serial);
            self.acked = false;
        }
    }

    #[inline]
    pub fn acked(&mut self, serial: u32) {
        if self.serial == Some(serial) {
            self.acked = true;
        }
    }

    /// The client committed. Returns whether this answered the owed size.
    #[inline]
    #[must_use]
    pub fn committed(&mut self) -> bool {
        if !self.acked {
            return false;
        }

        *self = Self::default();

        true
    }

    #[inline]
    #[must_use]
    pub fn waiting(self) -> bool {
        self.serial.is_some()
    }
}
