//! Fractional scale: which surface a preferred-scale event belongs to.

/// A surface of screen `u32` whose scale the compositor reports.
#[derive(Clone, Copy)]
pub enum ScaleTarget {
    /// The rail and dashboard layer surface.
    Rail(u32),
    /// The detail popup of the screen.
    Popup(u32),
}

impl From<u32> for ScaleTarget {
    #[inline]
    fn from(id: u32) -> Self {
        Self::Rail(id)
    }
}
