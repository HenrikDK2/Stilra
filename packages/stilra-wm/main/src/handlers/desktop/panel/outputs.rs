//! Telling the panel about outputs it can now see.

use crate::handlers::desktop::workspace::Announce as _;
use wayland_server::protocol::wl_output;
use wm_shell_model::panel::Panel;

pub(crate) trait PanelOutputs {
    fn output_enter(&mut self, out: &wl_output::WlOutput);
}

impl PanelOutputs for Panel {
    fn output_enter(&mut self, out: &wl_output::WlOutput) {
        for sub in &mut self.groups {
            sub.output_enter(out);
        }
    }
}
