//! Opening the panel from a compositor action.

use crate::state::State;
use crate::window_management::arrange::ArrangeState as _;
use stilra_protocols::server::panel::wm_panel_v1::Origin;
use wayland_server::Resource;
use wm_core::action::Action;

pub(crate) trait PanelState {
    fn show_panel(&mut self, action: Action);
}

impl PanelState for State {
    fn show_panel(&mut self, action: Action) {
        let origin = if action == Action::PanelClock {
            Origin::Clock
        } else {
            Origin::Status
        };

        let outputs = &self.outputs;
        let output = |index: usize| outputs.get(index).map(|output| output.id);
        let wanted = [
            output(self.model.focused_monitor()),
            output(self.displays.monitors.primary(outputs)),
        ];
        let panels = self.surfaces.iter().filter(|surface| {
            surface.mapped
                && surface.layer_shell.role.is_some()
                && self
                    .panel
                    .clients
                    .iter()
                    .any(|obj| obj.id().same_client_as(&surface.obj.id()))
        });
        // The focused monitor's panel, else the primary one's.
        let target = panels.min_by_key(|surface| {
            wanted
                .iter()
                .position(|output| *output == Some(surface.layer_shell.output))
                .unwrap_or(wanted.len())
        });

        if let Some(target) = target
            && self.demand_focus != Some(target.id)
        {
            self.demand_focus = Some(target.id);
            self.arrange();
        }

        for obj in &self.panel.clients {
            obj.show(origin);
        }
    }
}
