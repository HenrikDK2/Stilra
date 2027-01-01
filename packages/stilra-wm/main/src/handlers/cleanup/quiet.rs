//! Cheap emptiness checks that let an empty-poll cleanup skip sweeps with nothing to sweep.

use crate::state::State;
pub(crate) use wm_seat_model::client::disconnect_count;

/// Lifecycle quiet behaviour of the compositor.
pub(crate) trait LifecycleQuietState {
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

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use crate::handlers::cleanup::LifecycleCleanupState as _;
    use crate::user_data::Data;
    use wayland_protocols_wlr::output_power_management::v1::server::zwlr_output_power_v1::ZwlrOutputPowerV1;
    use wayland_server::Resource as _;
    use wm_seat_model::{client::note_disconnect, quiet::QuietScan};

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
        assert!(!idle);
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
            .create_resource::<ZwlrOutputPowerV1, _, State>(&handle, 1, Data(0))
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
