/// A pause stops new submissions while an outstanding completion drains.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    Active,
    Draining,
    Paused,
}

impl Phase {
    pub fn pause(&mut self, pending: bool) {
        *self = if pending {
            Self::Draining
        } else {
            Self::Paused
        };
    }

    pub fn drained(&mut self) -> bool {
        if *self == Self::Draining {
            *self = Self::Paused;
            return true;
        }

        false
    }
}
