use std::{ops::ControlFlow, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Revision(u64);

/// Card identity and lifetime, independent of the surface used to paint it.
pub(super) struct Content<R> {
    duration: u64,
    revision: Revision,
    pub(super) visible: Option<(R, u64)>,
}

impl<R> Content<R> {
    pub(super) fn new(duration: Duration) -> Self {
        Self {
            duration: u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX),
            revision: Revision(0),
            visible: None,
        }
    }

    pub(super) fn request(&mut self) -> Revision {
        self.revision.0 = self.revision.0.wrapping_add(1);
        self.revision
    }

    /// Applying deferred work still happens; only its obsolete card is discarded.
    pub(super) fn complete(&mut self, revision: Revision, reading: R, now: u64) -> bool {
        if revision != self.revision {
            return false;
        }

        self.visible = Some((reading, now.saturating_add(self.duration)));
        true
    }

    /// Expiring a card hides it while pending work keeps the session alive.
    pub(super) fn advance(&mut self, now: u64, pending: bool) -> ControlFlow<(), bool> {
        let expired = self
            .visible
            .as_ref()
            .is_some_and(|(_, deadline)| now >= *deadline);

        if expired {
            self.visible = None;
        }

        if self.visible.is_none() && !pending {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(expired)
        }
    }
}

#[cfg(test)]
mod tests;
