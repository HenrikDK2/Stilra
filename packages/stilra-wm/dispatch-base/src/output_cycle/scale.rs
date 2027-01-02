//! Applying configured output scales and positions at startup and on reload.
use super::OutputEffects;
use super::relayout::{keep_pointer, pointer_spot};
use super::size::{damage_output_layout, outputs_changed, refresh_output_layout};
use super::size::{repack_outputs, sync_output_monitors};
use crate::State;
use wm_capture_ops::share::actions::ShareActions as _;
use wm_output::apply::{Applied, ScaleContext, ScaleRequest, apply_scales};
use wm_settings::config::{NamedOutput, XwaylandScale};
use wm_trace_model::Event;
use wm_window::outputs::trace_outputs;

/// Applies each output's configured scale, position and transform (see
/// [`apply_scales`]). A change re-places the outputs, resends output state,
/// and moves every surface to its output's scale on the next arrange.
pub fn set_output_scales<E: OutputEffects>(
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
        sync_output_monitors::<E>(state);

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

        refresh_output_layout::<E>(state);
    } else {
        outputs_changed::<E>(state);
    }
}

fn trace_scale(state: &mut State) {
    let (width, height) = state.outputs[0].logical_size();
    let text = format!("output-scale {}@{width}x{height}", state.scale.label());
    state.trace.push(Event::Text(text.into()));
}

pub fn sync_output_gap_scales(state: &mut State) {
    for (index, output) in state.outputs.iter().enumerate() {
        state
            .model
            .set_monitor_gap_scale(index, output.scale.units_120());
    }
}
