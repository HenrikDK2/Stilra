//! Outputs going away and coming back: `output NAME { enabled = no }` and monitors that
//! are plugged and unplugged. Both run the same path.
use super::settings::{follow_monitor_settings, set_headless_modes};
use super::{OutputEffects, relayout::start_on_primary, scale::set_output_scales};
use crate::State;
use crate::output_globals::register_output;
use wayland_server::DisplayHandle;
use wm_idle::stages::IdleStagesState as _;
use wm_output::outputs::Output;
use wm_settings::config::{Config, NamedOutput};
use wm_trace_model::Event;
use wm_window::outputs::{add_outputs, trace_outputs};

/// A monitor that is plugged in, as the display backend found it.
#[derive(Clone)]
pub struct Connected {
    /// The same for a monitor that comes back.
    pub id: u32,
    /// The connector.
    pub name: String,
    /// Make, model and serial; empty without EDID.
    pub description: String,
    pub size: (i32, i32),
    pub refresh_mhz: i32,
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

/// `monitors` are all that are plugged in now. Those turned off in the config stay off.
/// The last output stays when nothing is connected, so that windows keep a place.
pub fn monitors_connected<E: OutputEffects>(wm: &mut State, monitors: &[Connected]) {
    for monitor in monitors {
        let known = |output: &Output| output.id == monitor.id;

        if !wm.outputs.iter().chain(&wm.displays.unplugged).any(known) {
            let output = Output::new(monitor.id, monitor.size.0, monitor.size.1);
            wm.displays.unplugged.push(output);
        }
    }

    let mut identity_changed = false;
    for output in wm.outputs.iter_mut().chain(&mut wm.displays.unplugged) {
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

    let changed = follow_monitor_settings::<E>(wm, |state| {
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
        wm.consent.share.refresh_mhz = wm.outputs[0].refresh_mhz as u32;
        (wm.arranger.full)(wm);
    }
}

/// Startup output set: `count` outputs at `refresh_mhz`, the disabled
/// ones turned off, then one global per output.
pub fn start_outputs<E: OutputEffects>(
    state: &mut State,
    display: &DisplayHandle,
    refresh_mhz: i32,
    count: usize,
    config: &Config,
    backend: &str,
) {
    state.displays.monitors.configure(config);
    state.outputs[0].refresh_mhz = refresh_mhz;
    add_outputs(state, count - 1);

    if backend == "headless" {
        set_headless_modes(state);
    }

    let switched = switch_outputs::<E>(state, &config.named_outputs);
    state.displays.scaling.output_transforms = backend != "kms";
    wm_xwayland::set_acceleration(config.xwayland_acceleration);
    set_output_scales::<E>(
        state,
        config.scale_120,
        &config.named_outputs,
        config.xwayland_scale,
        true,
    );

    if switched {
        (state.arranger.full)(state);
    }

    start_on_primary(state);
    state.dirty.add(state.bounds());
    trace_outputs(state);
    crate::output_globals::register(display, state);
}

/// Takes away outputs that are unplugged or have `enabled = no`, and brings back those
/// that are plugged in and enabled. One output always stays. Returns whether the lists changed.
///
/// Windows stay on their workspaces: workspaces of an unplugged output become hidden
/// and can be switched to on the remaining outputs. Layer surfaces of an unplugged
/// output are closed.
pub fn switch_outputs<E: OutputEffects>(state: &mut State, named: &[NamedOutput]) -> bool {
    let away = |output: &Output| {
        !output.connected
            || output
                .settings(named)
                .is_some_and(|settings| settings.enabled == Some(false))
    };
    let mut changed = false;

    while let Some(index) = state
        .displays
        .unplugged
        .iter()
        .position(|output| !away(output))
    {
        let output = state.displays.unplugged.remove(index);
        let (id, text) = (output.id, format!("output-added {}", output.name));
        state.trace.push(Event::Text(text.into()));
        // Ids grow in the order of connecting, so automatic positions do not swap.
        let place = state.outputs.partition_point(|other| other.id < id);
        state.outputs.insert(place, output);
        state.follow_screen_off(id);
        changed = true;
    }

    while state.outputs.len() > 1 {
        let Some(index) = state.outputs.iter().position(away) else {
            break;
        };

        take_output::<E>(state, index);
        changed = true;
    }

    changed
}

/// Moves the output at `index` to the unplugged ones and returns its name.
pub fn take_output<E: OutputEffects>(state: &mut State, index: usize) -> String {
    let mut output = state.outputs.remove(index);
    output.headless_deadline_ns = 0;
    E::forget_output_power(state, output.id);

    let name = output.name.clone();
    let text = format!("output-removed {name}");
    state.trace.push(Event::Text(text.into()));
    state.displays.unplugged.push(output);

    name
}

pub trait HotplugState {
    /// Removes the globals of unplugged outputs and creates missing ones.
    /// Runs before each draw, where the display handle is at hand.
    fn sync_output_globals(&mut self, display: &DisplayHandle) -> bool;
}

impl HotplugState for State {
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
                register_output(self, display, index);
                changed = true;
            }
        }

        changed
    }
}
