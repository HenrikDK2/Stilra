//! Sending the panel what changed since the last pass.

use super::sketch::{refresh_sketch, surface_indices};
use wm_links::panel_batch::PanelCaptureState as _;
use wm_state::State;

pub trait PanelRequestState {
    fn flush_panel(&mut self);
}

impl PanelRequestState for State {
    #[inline]
    fn flush_panel(&mut self) {
        if !std::mem::take(&mut self.panel.dirty) {
            return;
        }

        self.flush_panel_capture();

        if self.panel.clients.is_empty() {
            return;
        }

        let mut changed = false;
        let surfaces = surface_indices(self);

        for i in 0..10 {
            if refresh_sketch(self, i, &surfaces) {
                for obj in &self.panel.clients {
                    self.panel.sketches[i].send(obj, i);
                }

                changed = true;
            }
        }

        if changed {
            for obj in &self.panel.clients {
                obj.done();
            }
        }
    }
}
