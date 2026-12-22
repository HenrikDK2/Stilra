//! Outputs going away and coming back: `output NAME { enabled = no }` today,
//! connector hotplug later. Both run the same path.

use crate::state::State;
use wayland_server::DisplayHandle;
use wm_core::config::{Config, NamedOutput};

impl State {
    /// Startup output set: `count` outputs at `refresh_mhz`, the disabled
    /// ones turned off, then one global per output.
    pub fn start_outputs(
        &mut self,
        display: &DisplayHandle,
        refresh_mhz: i32,
        count: usize,
        config: &Config,
        backend: &str,
    ) {
        self.outputs[0].refresh_mhz = refresh_mhz;
        self.add_outputs(count - 1);

        if backend == "headless" {
            for output in &mut self.outputs {
                let mode = config
                    .named_output(&output.name)
                    .and_then(|output| output.mode);

                if let Some(mode) = mode {
                    output.set_native_size((mode.width, mode.height));
                    output.refresh_mhz = mode.refresh_mhz.unwrap_or(refresh_mhz);
                }
            }
        }

        if self.apply_output_states(&config.named_outputs) {
            self.arrange();
        }

        self.displays.scaling.output_transforms = backend != "kms";
        crate::xwayland::set_acceleration(config.xwayland_acceleration);
        self.set_output_scales(
            config.scale_120,
            &config.named_outputs,
            config.xwayland_scale,
            true,
        );
        self.dirty.add(self.bounds());
        self.trace_outputs();
        crate::handlers::output::register(display, self);
    }

    /// Unplugs outputs with `enabled = no` and plugs back unplugged outputs
    /// no longer disabled. One output always stays.
    ///
    /// Windows stay on their workspaces: workspaces of an unplugged output
    /// become hidden and can be switched to on the remaining outputs. Layer
    /// surfaces of an unplugged output move to the primary output on the
    /// caller's next arrange. Returns whether the output set changed.
    pub fn apply_output_states(&mut self, named: &[NamedOutput]) -> bool {
        let disabled = |name: &str| named.iter().any(|o| o.name == name && !o.enabled);
        let mut changed = false;

        while let Some(index) = self
            .displays
            .unplugged
            .iter()
            .position(|o| !disabled(&o.name))
        {
            let output = self.displays.unplugged.remove(index);
            let (id, text) = (output.id, format!("output-added {}", output.name));
            self.trace.push(crate::trace::Event::Text(text.into()));
            self.outputs.push(output);
            self.follow_screen_off(id);
            changed = true;
        }

        // Add the new monitor slots before removing old ones by index.
        if changed {
            self.sync_output_monitors();
        }

        while self.outputs.len() > 1 {
            let Some(index) = self.outputs.iter().position(|o| disabled(&o.name)) else {
                break;
            };

            let mut output = self.outputs.remove(index);
            output.headless_deadline_ns = 0;
            self.forget_output_power(output.id);
            self.model.remove_monitor(index);

            let text = format!("output-removed {}", output.name);
            self.trace.push(crate::trace::Event::Text(text.into()));
            self.displays.unplugged.push(output);
            changed = true;
        }

        if !changed {
            return false;
        }

        self.repack_outputs();
        self.lock_outputs_changed();
        self.trace_outputs();
        self.damage_output_layout(self.bounds());
        self.announce_scale();
        self.sync_output_monitors();

        true
    }

    /// Removes the globals of unplugged outputs and creates missing ones.
    /// Runs before each draw, where the display handle is at hand.
    pub(crate) fn sync_output_globals(&mut self, display: &DisplayHandle) -> bool {
        let mut changed = false;

        for output in &mut self.displays.unplugged {
            if let Some(global) = output.global.take() {
                display.remove_global::<State>(global);
                changed = true;
            }
        }

        for index in 0..self.outputs.len() {
            if self.outputs[index].global.is_none() {
                self.register_output(display, index);
                changed = true;
            }
        }

        changed
    }
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn output_swap_switches_to_a_previously_disabled_monitor_in_one_reload() {
    let (harness, _client) = crate::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    state.add_outputs(1);
    let mut first = NamedOutput::new(&state.outputs[0].name);
    let mut second = NamedOutput::new(&state.outputs[1].name);
    second.enabled = false;
    assert!(state.apply_output_states(std::slice::from_ref(&second)));
    assert_eq!(state.outputs[0].name, first.name);
    first.enabled = false;
    assert!(state.apply_output_states(std::slice::from_ref(&first)));
    assert_eq!(state.outputs.len(), 1);
    assert_eq!(state.outputs[0].name, second.name);
    assert!(!state.apply_output_states(&[first, second]));
    assert_eq!(state.outputs.len(), 1);
}
