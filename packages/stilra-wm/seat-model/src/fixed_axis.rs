//! The axis an interactive resize keeps in place. No `State`.

/// The axis a resize keeps in place.
#[derive(Clone, Copy, Default)]
pub enum FixedAxis {
    #[default]
    None,
    X(i32),
    Y(i32),
}

impl FixedAxis {
    #[inline]
    #[must_use]
    pub fn point(self, x: i32, y: i32) -> (i32, i32) {
        match self {
            Self::None => (x, y),
            Self::X(fixed) => (fixed, y),
            Self::Y(fixed) => (x, fixed),
        }
    }
}
