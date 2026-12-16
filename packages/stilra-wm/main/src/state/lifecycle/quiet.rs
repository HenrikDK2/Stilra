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

#[cfg(test)]
mod tests {
    use super::*;
    use wayland_protocols_wlr::output_power_management::v1::server::zwlr_output_power_v1::ZwlrOutputPowerV1;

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
