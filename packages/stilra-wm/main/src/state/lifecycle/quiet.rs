//! Cheap emptiness checks that let an empty-poll cleanup skip sweeps with nothing to sweep.

use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Client disconnects since start; `Origin::disconnected` and its peers bump it.
static DISCONNECTS: AtomicU64 = AtomicU64::new(0);

/// An idle poll rescans object liveness at least this often, in case a disconnect went unnoticed.
const SAFETY_SWEEP: Duration = Duration::from_secs(1);

pub(crate) fn note_disconnect() {
    DISCONNECTS.fetch_add(1, Ordering::Relaxed);
}

/// Decides which empty polls rescan the `object_info` loops of `cleanup_resources`.
#[derive(Default)]
pub(crate) struct QuietScan {
    seen: u64,
    last: Option<Instant>,
}

impl QuietScan {
    /// Whether an empty poll must scan: a disconnect since the last scan, or the safety sweep.
    pub(crate) fn due(&mut self, now: Instant, disconnects: u64) -> bool {
        let due = self
            .last
            .is_none_or(|last| now.duration_since(last) >= SAFETY_SWEEP)
            || disconnects != self.seen;

        if due {
            self.seen = disconnects;
            self.last = Some(now);
        }

        due
    }
}

impl State {
    /// Whether this poll's tracked-object scan runs; always without the switch.
    pub(super) fn tracked_scan_due(&mut self) -> bool {
        // opt-switch: owner=lead since=2026-12-16
        !stilra_sys::opt!("wm-cleanup-quiet-poll")
            || self
                .quiet_scan
                .due(Instant::now(), DISCONNECTS.load(Ordering::Relaxed))
    }

    /// Whether `forget_dead_consents` has no dialogs or gated lists to look at.
    pub(super) fn consents_empty(&self) -> bool {
        self.policy.pending.is_empty() && self.policy.nothing_gated()
    }

    /// Whether `cleanup_foreign_links` has no exports or imports to look at.
    pub(super) fn foreign_links_empty(&self) -> bool {
        self.foreign_links.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wayland_protocols_wlr::output_power_management::v1::server::zwlr_output_power_v1::ZwlrOutputPowerV1;

    #[test]
    fn quiet_scan_follows_disconnects_and_the_safety_sweep() {
        let start = Instant::now();
        let mut scan = QuietScan::default();
        assert!(scan.due(start, 0), "first poll scans");
        assert!(
            !scan.due(start + Duration::from_millis(10), 0),
            "idle skips"
        );
        assert!(!scan.due(start + Duration::from_millis(990), 0));
        assert!(
            scan.due(start + Duration::from_millis(1000), 0),
            "safety sweep"
        );
        let t = start + Duration::from_millis(1100);
        assert!(!scan.due(t, 0));
        assert!(scan.due(t, 1), "disconnect scans on the next poll");
        assert!(!scan.due(t, 1), "and only once");
    }

    #[test]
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

    #[test]
    fn empty_state_has_nothing_to_sweep() {
        let (_display, state, _client) = crate::backend::kms::cursor_state();
        assert!(state.consents_empty());
        assert!(state.foreign_links_empty());
        assert!(state.idle.power_objects.is_empty());
    }

    #[test]
    fn disconnect_still_cleans_tracked_resources() {
        let (display, mut state, _client) = crate::backend::kms::cursor_state();
        let handle = display.handle();
        let client = state.surfaces[0].obj.client().unwrap();
        let object = client
            .create_resource::<ZwlrOutputPowerV1, _, State>(&handle, 1, 0)
            .unwrap();
        state.idle.power_objects.push(object.clone());
        state.cleanup();
        assert_eq!(state.idle.power_objects.len(), 1, "live object is kept");

        handle
            .backend_handle()
            .destroy_object::<State>(&object.id())
            .unwrap();
        state.cleanup();
        assert!(state.idle.power_objects.is_empty());
    }
}
