//! Applying configured output scales and positions at startup and on reload.

use crate::capture::share::ShareActions as _;
use crate::commit::cursor_surface::CursorSurfaceStateOps as _;
use crate::output::output_size::damage_output_layout;
use crate::output::output_size::frame_bytes;
use crate::output::output_size::outputs_changed;
use crate::output::output_size::refresh_output_layout;
use crate::output::output_size::repack_outputs;
use crate::output::output_size::sync_output_monitors;
use crate::output::outputs::output_at;
use crate::output::outputs::trace_outputs;
use crate::output::relayout::keep_pointer;
use crate::output::relayout::pointer_spot;
use crate::render::color_announce::ColorState as _;
use crate::scale::Scale;
use crate::state::State;
use crate::state::access::AccessState as _;
use crate::trace::Event;
use wm_core::config::NamedOutput;
use wm_core::config::XwaylandScale;
use wm_output::apply::Applied;
use wm_output::apply::ScaleContext;
use wm_output::apply::ScaleRequest;
use wm_output::apply::apply_scales;

pub trait OutputScaleState {
    /// X root units use one scale across the packed canvas.
    fn xscale(&self) -> Scale;
}

impl OutputScaleState for State {
    fn xscale(&self) -> Scale {
        self.displays.scaling.xscale(self.scale)
    }
}

/// Applies each output's configured scale, position and transform (see
/// [`apply_scales`]). A change re-places the outputs, resends output state,
/// and moves every surface to its output's scale on the next arrange.
pub fn set_output_scales(
    state: &mut State,
    scale_120: Option<u32>,
    named: &[NamedOutput],
    xwayland: XwaylandScale,
    startup: bool,
) {
    let scope_damage = !startup && !state.clock.presentation && state.outputs.len() > 1;
    let prior_canvas = state.bounds();
    let pointer = pointer_spot(state);

    let context = ScaleContext {
        policy: &mut state.displays.scaling,
        outputs: &mut state.outputs,
        unplugged: &mut state.displays.unplugged,
    };

    let request = ScaleRequest {
        scale_120,
        named,
        xwayland,
        record_previous: scope_damage,
    };

    let Applied { changed, previous } = apply_scales(context, &request);

    if !changed && !startup {
        return;
    }

    if repack_outputs(state) {
        state.stop_direct_captures();
    }

    keep_pointer(state, &pointer);
    trace_scale(state);

    if startup {
        sync_output_monitors(state);

        if changed {
            trace_outputs(state);
        }

        return;
    }

    trace_outputs(state);

    if scope_damage && prior_canvas == state.bounds() {
        for (id, before, changed) in previous {
            let Some(after) = state.outputs.iter().find(|output| output.id == id) else {
                continue;
            };

            let after = after.canvas;

            if before != after || changed {
                damage_output_layout(state, after);
            }

            if before != after {
                damage_output_layout(state, before);
            }
        }

        refresh_output_layout(state);
    } else {
        outputs_changed(state);
    }
}

/// Applies named HDR switches on the headless backend. The backend default
/// fills unset switches, including for outputs that are currently unplugged.
pub(crate) fn set_named_hdr(
    state: &mut State,
    named: &[NamedOutput],
    global: Option<wm_core::config::HdrMode>,
    settings: &crate::render::output_color::Settings,
) {
    let configured: Vec<_> = named
        .iter()
        .filter_map(|output| Some((output.name.clone(), output.hdr?)))
        .collect();
    if state.hdr.per_output.is_some() {
        let hdr = &mut state.hdr;
        let outputs = state.outputs.iter().chain(&state.displays.unplugged);
        hdr.overrides.retain(|(name, _)| {
            let description = outputs
                .clone()
                .find(|output| output.name == *name)
                .map_or("", |output| output.description.as_str());
            lookup_hdr(&hdr.named, name, description).or(hdr.global)
                == lookup_hdr(&configured, name, description).or(global)
        });
    }

    state.hdr.named = configured;
    state.hdr.global = global;
    reapply_hdr(state, settings);
}

/// The `hdr` mode of output `name`: runtime choice, config, `output { hdr }`.
pub(crate) fn hdr_mode(state: &State, name: &str) -> Option<wm_core::config::HdrMode> {
    let description = state
        .outputs
        .iter()
        .chain(&state.displays.unplugged)
        .find(|output| output.name == name)
        .map_or("", |output| output.description.as_str());

    lookup_hdr(&state.hdr.overrides, name, "")
        .or_else(|| lookup_hdr(&state.hdr.named, name, description))
        .or(state.hdr.global)
}

/// Re-evaluates every output's HDR switch: runtime mode, then config, then default.
pub(crate) fn reapply_hdr(state: &mut State, settings: &crate::render::output_color::Settings) {
    use wm_core::config::HdrMode;

    let Some(default) = state.hdr.per_output else {
        return;
    };

    let was_mixed = mixed_hdr(state);
    let mut changed = false;

    let plugged = state.outputs.len();

    for index in 0..plugged + state.displays.unplugged.len() {
        let output = if index < plugged {
            &state.outputs[index]
        } else {
            &state.displays.unplugged[index - plugged]
        };

        let hdr = match hdr_mode(state, &output.name) {
            Some(HdrMode::On) => true,
            Some(HdrMode::Off) => false,
            Some(HdrMode::Auto) => state
                .hdr
                .auto
                .iter()
                .any(|(held, auto)| *held == output.name && auto.engaged()),
            None => default,
        };

        let output = if index < plugged {
            &mut state.outputs[index]
        } else {
            &mut state.displays.unplugged[index - plugged]
        };

        if output.hdr != hdr {
            output.hdr = hdr;
            changed = true;
            state.dirty.add(output.canvas);
        }
    }

    let has_stage = state.render.output_color.is_some();
    sync_per_output_hdr(state, settings);

    if changed
        && has_stage
        && let Some(hdr) = &state.render.output_color
    {
        if was_mixed != mixed_hdr(state) {
            let tuning = hdr.tuning.clone();
            crate::render::sdr_output::configure(state, &tuning);
        }

        crate::render::hdr_surface::invalidate_shadows(state);
        state.announce_output_color();
    }
}

pub(crate) fn sync_per_output_hdr(
    state: &mut State,
    settings: &crate::render::output_color::Settings,
) {
    use crate::render::output_color::start_with_target;
    use crate::render::output_color::{self};

    if state.hdr.per_output.is_none() {
        return;
    }

    if state.outputs.iter().any(|output| output.hdr) {
        if state.render.output_color.is_none() {
            let pixels =
                crate::backend::kms::Pixels::Memory(vec![0; frame_bytes(state) / 4].into());
            start_with_target(state, settings.clone(), pixels);
        }
    } else if output_color::stop(state).is_some() {
        state.set_output_color(Default::default());
        output_color::start_sdr(state, settings.clone());
        state.dirty.add(state.bounds());
    }
}

pub(crate) fn mixed_hdr(state: &State) -> bool {
    state.hdr.per_output.is_some()
        && state.render.output_color.is_some()
        && state.outputs.iter().any(|output| !output.hdr)
}

fn trace_scale(state: &mut State) {
    let (width, height) = state.outputs[0].logical_size();
    let text = format!("output-scale {}@{width}x{height}", state.scale.label());
    state.trace.push(Event::Text(text.into()));
}

pub(super) fn sync_output_gap_scales(state: &mut State) {
    for (index, output) in state.outputs.iter().enumerate() {
        state
            .model
            .set_monitor_gap_scale(index, output.scale.units_120());
    }
}

/// Loads cursor images for the scale of the output under the pointer.
pub(crate) fn follow_cursor_scale(state: &mut State) {
    let index = output_at(state, state.pointer.hover.position);
    let scale = state.outputs[index].scale;

    if scale == state.pointer.cursor.scale() {
        return;
    }

    let client_cursor = state.pointer.cursor.source.clone();
    state.pointer.cursor.set_scale(scale);

    if client_cursor.is_some() {
        state.pointer.cursor.source = client_cursor;
        state.apply_client_cursor();
    }
}

fn lookup_hdr(
    list: &[(String, wm_core::config::HdrMode)],
    connector: &str,
    description: &str,
) -> Option<wm_core::config::HdrMode> {
    let lookup = |name| {
        list.iter()
            .find(|(held, _)| held == name)
            .map(|(_, mode)| *mode)
    };
    (!description.is_empty())
        .then(|| lookup(description))
        .flatten()
        .or_else(|| lookup(connector))
}
