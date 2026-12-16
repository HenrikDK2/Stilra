//! Cheap emptiness checks that let an empty-poll cleanup skip sweeps with nothing to sweep.

use super::*;

impl State {
    /// Whether `forget_dead_consents` has no dialogs or gated lists to look at.
    pub(super) fn consents_empty(&self) -> bool {
        self.policy.pending.is_empty() && self.policy.nothing_gated()
    }

    /// Whether `cleanup_foreign_links` has no exports or imports to look at.
    pub(super) fn foreign_links_empty(&self) -> bool {
        self.foreign_links.is_empty()
    }
}
