//! Outputs going away and coming back: `output NAME { enabled = no }` today,
//! connector hotplug later. Both run the same path.

use super::State;
use wayland_server::DisplayHandle;

impl State {
    /// Startup output set: `count` outputs at `refresh_mhz`, the disabled
    /// ones turned off, then one global per output.
    pub fn start_outputs(
        &mut self,
        display: &DisplayHandle,
        refresh_mhz: i32,
        count: usize,
        disabled: &[String],
    ) {
        self.outputs[0].refresh_mhz = refresh_mhz;
        self.add_outputs(count - 1);
        self.apply_output_states(disabled);
        crate::handlers::output::register(display, self);
    }

    /// Unplugs outputs named in `disabled` and plugs back unplugged outputs
    /// no longer named. One output always stays.
    ///
    /// Windows stay on their workspaces: workspaces of an unplugged output
    /// become hidden and can be switched to on the remaining outputs. Layer
    /// surfaces of an unplugged output move to the primary output.
    pub fn apply_output_states(&mut self, disabled: &[String]) {
        let mut changed = false;

        while self.outputs.len() > 1 {
            let Some(index) = self.outputs.iter().position(|o| disabled.contains(&o.name)) else {
                break;
            };

            let output = self.outputs.remove(index);
            self.model.remove_monitor(index);

            let text = format!("output-removed {}", output.name);
            self.trace.push(crate::trace::Event::Text(text.into()));
            self.unplugged.push(output);
            changed = true;
        }

        while let Some(index) = self
            .unplugged
            .iter()
            .position(|o| !disabled.contains(&o.name))
        {
            let output = self.unplugged.remove(index);
            let text = format!("output-added {}", output.name);
            self.trace.push(crate::trace::Event::Text(text.into()));
            self.outputs.push(output);
            changed = true;
        }

        if !changed {
            return;
        }

        self.repack_outputs();
        self.trace_outputs();
        self.outputs_changed();
    }

    /// Removes the globals of unplugged outputs and creates missing ones.
    /// Runs before each draw, where the display handle is at hand.
    pub(crate) fn sync_output_globals(&mut self, display: &DisplayHandle) {
        for output in &mut self.unplugged {
            if let Some(global) = output.global.take() {
                display.remove_global::<State>(global);
            }
        }

        for index in 0..self.outputs.len() {
            if self.outputs[index].global.is_none() {
                self.register_output(display, index);
            }
        }
    }
}
