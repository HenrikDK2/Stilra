//! Outputs going away and coming back: `output NAME { enabled = no }` and monitors that
//! are plugged and unplugged. Both run the same path.

use crate::output::relayout::OutputRelayoutState;
use crate::{
    prelude::*,
    state::{Output, State},
};
use wayland_server::DisplayHandle;
use wm_core::config::{Config, NamedOutput};

/// A monitor that is plugged in, as the display backend found it.
#[derive(Clone)]
pub(crate) struct Connected {
    /// The same for a monitor that comes back.
    pub(crate) id: u32,
    /// The connector.
    pub(crate) name: String,
    /// Make, model and serial; empty without EDID.
    pub(crate) description: String,
    pub(crate) size: (i32, i32),
    pub(crate) refresh_mhz: i32,
}

impl Connected {
    /// Applies a mode change after capturing the previous output layout.
    fn update_mode(&self, output: &mut Output) -> bool {
        if (output.native_size(), output.refresh_mhz) == (self.size, self.refresh_mhz) {
            return false;
        }

        output.set_native_size(self.size);
        output.refresh_mhz = self.refresh_mhz;
        true
    }
}

/// Output hotplug behaviour of the compositor.
pub trait OutputHotplugState {
    /// `monitors` are all that are plugged in now. Those turned off in the config stay off.
    /// The last output stays when nothing is connected, so that windows keep a place.
    fn monitors_connected(&mut self, monitors: &[Connected]);
    /// Startup output set: `count` outputs at `refresh_mhz`, the disabled
    /// ones turned off, then one global per output.
    fn start_outputs(
        &mut self,
        display: &DisplayHandle,
        refresh_mhz: i32,
        count: usize,
        config: &Config,
        backend: &str,
    );
    /// Applies only the `enabled` settings of `named`; returns whether the outputs changed.
    #[cfg(feature = "unit-tests")]
    fn apply_output_states(&mut self, named: &[NamedOutput]) -> bool;
    /// Takes away outputs that are unplugged or have `enabled = no`, and brings back those
    /// that are plugged in and enabled. One output always stays. Returns whether the lists changed.
    ///
    /// Windows stay on their workspaces: workspaces of an unplugged output become hidden
    /// and can be switched to on the remaining outputs. Layer surfaces of an unplugged
    /// output are closed.
    fn switch_outputs(&mut self, named: &[NamedOutput]) -> bool;
    /// Moves the output at `index` to the unplugged ones and returns its name.
    fn take_output(&mut self, index: usize) -> String;
    /// Removes the globals of unplugged outputs and creates missing ones.
    /// Runs before each draw, where the display handle is at hand.
    fn sync_output_globals(&mut self, display: &DisplayHandle) -> bool;
}

impl OutputHotplugState for State {
    fn monitors_connected(&mut self, monitors: &[Connected]) {
        for monitor in monitors {
            let known = |output: &Output| output.id == monitor.id;

            if !self
                .outputs
                .iter()
                .chain(&self.displays.unplugged)
                .any(known)
            {
                let output = Output::new(monitor.id, monitor.size.0, monitor.size.1);
                self.displays.unplugged.push(output);
            }
        }

        let mut identity_changed = false;
        for output in self.outputs.iter_mut().chain(&mut self.displays.unplugged) {
            // perf-ok: small fixed list (the connected monitors).
            let monitor = monitors.iter().find(|monitor| monitor.id == output.id);
            output.connected = monitor.is_some();

            if let Some(monitor) = monitor {
                identity_changed |=
                    output.name != monitor.name || output.description != monitor.description;
                output.name.clone_from(&monitor.name);
                output.description.clone_from(&monitor.description);
            }
        }

        let changed = self.follow_monitor_settings(|state| {
            let mut changed = identity_changed;

            for monitor in monitors {
                let outputs = state
                    .outputs
                    .iter_mut()
                    .chain(&mut state.displays.unplugged);

                for output in outputs.filter(|output| output.id == monitor.id) {
                    changed |= monitor.update_mode(output);
                }
            }

            changed
        });

        if changed {
            self.consent.share.refresh_mhz = self.outputs[0].refresh_mhz as u32;
            self.arrange();
        }
    }

    fn start_outputs(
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
            self.set_headless_modes();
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

        self.start_on_primary();
        self.dirty.add(self.bounds());
        self.trace_outputs();
        crate::handlers::output::register(display, self);
    }

    #[cfg(feature = "unit-tests")]
    #[inline]
    fn apply_output_states(&mut self, named: &[NamedOutput]) -> bool {
        self.change_outputs(|state| state.switch_outputs(named))
    }

    fn switch_outputs(&mut self, named: &[NamedOutput]) -> bool {
        let away = |output: &Output| {
            !output.connected
                || output
                    .settings(named)
                    .is_some_and(|settings| settings.enabled == Some(false))
        };
        let mut changed = false;

        while let Some(index) = self
            .displays
            .unplugged
            .iter()
            .position(|output| !away(output))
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
            let Some(index) = self.outputs.iter().position(away) else {
                break;
            };

            self.take_output(index);
            changed = true;
        }

        changed
    }

    fn take_output(&mut self, index: usize) -> String {
        let mut output = self.outputs.remove(index);
        output.headless_deadline_ns = 0;
        self.forget_output_power(output.id);

        let name = output.name.clone();
        let text = format!("output-removed {name}");
        self.trace.push(crate::trace::Event::Text(text.into()));
        self.displays.unplugged.push(output);

        name
    }

    fn sync_output_globals(&mut self, display: &DisplayHandle) -> bool {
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
mod tests;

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
