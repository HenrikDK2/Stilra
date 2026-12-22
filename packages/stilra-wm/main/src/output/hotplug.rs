//! Outputs going away and coming back: `output NAME { enabled = no }` today,
//! connector hotplug later. Both run the same path.

use crate::state::{Output, State};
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
        self.displays.monitors.configure(config);
        self.outputs[0].refresh_mhz = refresh_mhz;
        self.add_outputs(count - 1);

        if backend == "headless" {
            for output in &mut self.outputs {
                let mode = output
                    .settings(&config.named_outputs)
                    .and_then(|settings| settings.mode);

                if let Some(mode) = mode {
                    output.set_native_size((mode.width, mode.height));
                    output.refresh_mhz = mode.refresh_mhz.unwrap_or(refresh_mhz);
                }
            }
        }

        let switched = self.switch_outputs(&config.named_outputs);
        self.displays.scaling.output_transforms = backend != "kms";
        crate::xwayland::set_acceleration(config.xwayland_acceleration);
        self.set_output_scales(
            config.scale_120,
            &config.named_outputs,
            config.xwayland_scale,
            true,
        );

        if switched {
            self.arrange();
        }

        self.dirty.add(self.bounds());
        self.trace_outputs();
        crate::handlers::output::register(display, self);
    }

    /// Applies the `output` blocks of a reloaded config.
    pub(crate) fn reload_outputs(&mut self, config: &Config) {
        let changed = self.displays.monitors.configure(config);
        self.set_output_scales(
            config.scale_120,
            &config.named_outputs,
            config.xwayland_scale,
            false,
        );

        // `workspaces` and `primary` can change what the same outputs show.
        if !self.apply_output_states(&config.named_outputs) && changed {
            self.sync_output_monitors();
        }
    }

    /// Unplugs outputs with `enabled = no` and plugs back unplugged outputs
    /// no longer disabled. One output always stays.
    ///
    /// Windows stay on their workspaces: workspaces of an unplugged output
    /// become hidden and can be switched to on the remaining outputs. Layer
    /// surfaces of an unplugged output move to the primary output on the
    /// caller's next arrange. Returns whether the output set changed.
    pub fn apply_output_states(&mut self, named: &[NamedOutput]) -> bool {
        self.change_outputs(|state| state.switch_outputs(named))
    }

    /// Moves outputs between the plugged and the unplugged list as `enabled` says.
    fn switch_outputs(&mut self, named: &[NamedOutput]) -> bool {
        let disabled = |output: &Output| {
            output
                .settings(named)
                .is_some_and(|settings| settings.enabled == Some(false))
        };
        let mut changed = false;

        while let Some(index) = self
            .displays
            .unplugged
            .iter()
            .position(|output| !disabled(output))
        {
            let output = self.displays.unplugged.remove(index);
            let (id, text) = (output.id, format!("output-added {}", output.name));
            self.trace.push(crate::trace::Event::Text(text.into()));
            // Ids grow in the order of connecting, so automatic positions do not swap.
            let place = self.outputs.partition_point(|other| other.id < id);
            self.outputs.insert(place, output);
            self.follow_screen_off(id);
            changed = true;
        }

        while self.outputs.len() > 1 {
            let Some(index) = self.outputs.iter().position(disabled) else {
                break;
            };

            self.take_output(index);
            changed = true;
        }

        changed
    }

    /// Moves the output at `index` to the unplugged ones and returns its name.
    pub(super) fn take_output(&mut self, index: usize) -> String {
        let mut output = self.outputs.remove(index);
        output.headless_deadline_ns = 0;
        self.forget_output_power(output.id);

        let name = output.name.clone();
        let text = format!("output-removed {name}");
        self.trace.push(crate::trace::Event::Text(text.into()));
        self.displays.unplugged.push(output);

        name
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
    second.enabled = Some(false);
    assert!(state.apply_output_states(std::slice::from_ref(&second)));
    assert_eq!(state.outputs[0].name, first.name);
    first.enabled = Some(false);
    assert!(state.apply_output_states(std::slice::from_ref(&first)));
    assert_eq!(state.outputs.len(), 1);
    assert_eq!(state.outputs[0].name, second.name);
    assert!(!state.apply_output_states(&[first, second]));
    assert_eq!(state.outputs.len(), 1);
}
