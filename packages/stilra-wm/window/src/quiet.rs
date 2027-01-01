//! Cheap emptiness checks that let an empty-poll cleanup skip sweeps with nothing to sweep.

use wm_seat_model::client::disconnect_count;
use wm_state::State;

/// Lifecycle quiet behaviour of the compositor.
pub trait LifecycleQuietState {
    /// Whether this poll's tracked-object scan runs.
    fn tracked_scan_due(&mut self) -> bool;
    /// Whether `forget_dead_consents` has no dialogs or gated lists to look at.
    fn consents_empty(&self) -> bool;
    /// Whether `cleanup_foreign_links` has no exports or imports to look at.
    fn foreign_links_empty(&self) -> bool;
}

impl LifecycleQuietState for State {
    fn tracked_scan_due(&mut self) -> bool {
        self.cleanup
            .scan
            .due(stilra_sys::time::monotonic_ns(), disconnect_count())
    }

    #[inline]
    fn consents_empty(&self) -> bool {
        self.consent.pending.is_empty() && self.consent.policy.nothing_gated()
    }

    #[inline]
    fn foreign_links_empty(&self) -> bool {
        self.shell.links.is_empty()
    }
}
