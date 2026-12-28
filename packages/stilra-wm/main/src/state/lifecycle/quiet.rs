//! Cheap emptiness checks that let an empty-poll cleanup skip sweeps with nothing to sweep.

use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

/// Client disconnects since start; `Origin::disconnected` and its peers bump it.
static DISCONNECTS: AtomicU64 = AtomicU64::new(0);

/// An idle poll rescans object liveness at least this often, in case a disconnect went unnoticed.
const SAFETY_SWEEP_NS: u64 = 1_000_000_000;

pub(crate) fn note_disconnect() {
    DISCONNECTS.fetch_add(1, Ordering::Relaxed);
}

pub(super) fn disconnect_count() -> u64 {
    DISCONNECTS.load(Ordering::Relaxed)
}

/// Whether objects may have died since the last sweep, and whether the latest
/// client dispatch handled only pure frame-callback requests and commits.
pub(crate) struct Cleanup {
    pub(crate) destroyed: bool,
    pub(crate) scan: QuietScan,
    pub(crate) callback_requests: usize,
    pub(crate) callbacks_only: bool,
}

impl Default for Cleanup {
    fn default() -> Self {
        Self {
            destroyed: true,
            scan: Default::default(),
            callback_requests: 0,
            callbacks_only: false,
        }
    }
}

/// Decides which empty polls rescan the `object_info` loops of `cleanup_resources`.
#[derive(Default)]
pub(crate) struct QuietScan {
    seen: u64,
    last: Option<u64>,
}

impl QuietScan {
    /// Whether an empty poll must scan: a disconnect since the last scan, or the safety sweep.
    pub(crate) fn due(&mut self, now_ns: u64, disconnects: u64) -> bool {
        let due = self
            .last
            .is_none_or(|last| now_ns.saturating_sub(last) >= SAFETY_SWEEP_NS)
            || disconnects != self.seen;

        if due {
            self.seen = disconnects;
            self.last = Some(now_ns);
        }

        due
    }
}

impl State {
    /// Whether this poll's tracked-object scan runs; always without the switch.
    pub(super) fn tracked_scan_due(&mut self) -> bool {
        // opt-switch: owner=lead since=2026-12-16
        let quiet = stilra_sys::opt!("wm-cleanup-quiet-poll");
        if quiet {
            stilra_sys::opt_active!("wm-cleanup-quiet-poll");
        }
        !quiet
            || self.cleanup.scan.due(
                stilra_sys::time::monotonic_ns(),
                DISCONNECTS.load(Ordering::Relaxed),
            )
    }

    /// Whether `forget_dead_consents` has no dialogs or gated lists to look at.
    pub(super) fn consents_empty(&self) -> bool {
        self.consent.pending.is_empty() && self.consent.policy.nothing_gated()
    }

    /// Whether `cleanup_foreign_links` has no exports or imports to look at.
    pub(super) fn foreign_links_empty(&self) -> bool {
        self.shell.links.is_empty()
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use wayland_protocols_wlr::output_power_management::v1::server::zwlr_output_power_v1::ZwlrOutputPowerV1;

    #[stilra_unit::test]
    fn quiet_scan_follows_disconnects_and_the_safety_sweep() {
        let start = stilra_sys::time::monotonic_ns();
        let mut scan = QuietScan::default();
        assert!(scan.due(start, 0), "first poll scans");
        assert!(!scan.due(start + 10_000_000, 0), "idle skips");
        assert!(!scan.due(start + 990_000_000, 0));
        assert!(scan.due(start + 1_000_000_000, 0), "safety sweep");
        let t = start + 1_100_000_000;
        assert!(!scan.due(t, 0));
        assert!(scan.due(t, 1), "disconnect scans on the next poll");
        assert!(!scan.due(t, 1), "and only once");
    }

    #[stilra_unit::test]
    fn state_gate_scans_after_a_disconnect_and_skips_idle_polls() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        assert!(state.tracked_scan_due(), "first poll scans");
        let idle = state.tracked_scan_due();
        // opt-switch: owner=lead since=2026-12-16
        assert_eq!(idle, !stilra_sys::opt!("wm-cleanup-quiet-poll"));
        note_disconnect();
        assert!(
            state.tracked_scan_due(),
            "disconnect scans on the next poll"
        );
    }

    #[stilra_unit::test]
    fn empty_state_has_nothing_to_sweep() {
        let (_display, state, _client) = crate::backend::kms::cursor_state();
        assert!(state.consents_empty());
        assert!(state.foreign_links_empty());
        assert!(state.session.idle.power_objects.is_empty());
    }

    #[stilra_unit::test]
    fn disconnect_still_cleans_tracked_resources() {
        let (display, mut state, _client) = crate::backend::kms::cursor_state();
        let handle = display.handle();
        let client = state.surfaces[0].obj.client().unwrap();
        let object = client
            .create_resource::<ZwlrOutputPowerV1, _, State>(&handle, 1, 0)
            .unwrap();
        state.session.idle.power_objects.push(object.clone());
        state.cleanup();
        assert_eq!(
            state.session.idle.power_objects.len(),
            1,
            "live object is kept"
        );

        handle
            .backend_handle()
            .destroy_object::<State>(&object.id())
            .unwrap();
        state.cleanup();
        assert!(state.session.idle.power_objects.is_empty());
    }
}
