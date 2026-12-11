//! Work each main-loop pass does between dispatching events and drawing.

use super::State;
use wayland_server::{Display, DisplayHandle};

impl State {
    /// Send batched protocol updates, then prepare captures for the coming draw.
    pub(crate) fn before_draw(&mut self, display: &DisplayHandle) {
        let _prepare = stilra_trace::profile::span!("prepare-draw");
        // Input and inhibitor changes of this pass end idle before the frame is drawn.
        self.idle_after_dispatch();

        // First: the frame shows animations at the time it is drawn.
        if self.any_animation_active() {
            self.animate(stilra_sys::time::monotonic_ns());
        }

        let outputs_changed = self.sync_output_globals(display);

        if outputs_changed || self.panel.dirty {
            self.sync_workspace_groups(display);
        }

        if outputs_changed {
            let outputs = &self.outputs;
            self.wl_outputs.retain(|object| {
                let id = crate::handlers::output::output_id(object);
                outputs.iter().any(|output| output.id == id)
            });
        }

        self.flush_configures();
        #[cfg(feature = "testing")]
        crate::handlers::test_control::flush(self);
        self.flush_foreign(display);
        self.start_screenshot(display);
        self.flush_panel();
        self.flush_share();

        // Last: exclusions follow the surface state the flushes above settled.
        self.prepare_capture();
        self.prepare_share_indicator();
    }

    #[inline]
    pub(crate) fn flush_wayland(display: &mut Display<Self>) -> std::io::Result<()> {
        let _flush = stilra_trace::profile::span!("wayland-flush");
        display.flush_clients()
    }
}

#[cfg(test)]
#[path = "pass_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "pass_unit_tests.rs"]
mod unit_tests;
