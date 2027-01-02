//! Which outputs run in HDR: the config's switches, the runtime ones and the stage behind them.
use crate::output_color::{self, Settings, start_with_target};
use wm_core_api::pixels::Pixels;
use wm_render::color_announce::ColorState as _;
use wm_settings::config::NamedOutput;
use wm_state::State;

/// Applies named HDR switches on the headless backend. The backend default
/// fills unset switches, including for outputs that are currently unplugged.
pub fn set_named_hdr(
    state: &mut State,
    named: &[NamedOutput],
    global: Option<wm_settings::config::HdrMode>,
    settings: &Settings,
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
            State::listed_hdr(&hdr.named, name, description).or(hdr.global)
                == State::listed_hdr(&configured, name, description).or(global)
        });
    }

    state.hdr.named = configured;
    state.hdr.global = global;
    reapply_hdr(state, settings);
}

/// Re-evaluates every output's HDR switch: runtime mode, then config, then default.
pub fn reapply_hdr(state: &mut State, settings: &Settings) {
    use wm_settings::config::HdrMode;

    let Some(default) = state.hdr.per_output else {
        return;
    };

    let was_mixed = state.mixed_hdr();
    let mut changed = false;

    let plugged = state.outputs.len();

    for index in 0..plugged + state.displays.unplugged.len() {
        let output = if index < plugged {
            &state.outputs[index]
        } else {
            &state.displays.unplugged[index - plugged]
        };

        let hdr = match state.hdr_mode(&output.name) {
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
        if was_mixed != state.mixed_hdr() {
            let tuning = hdr.tuning.clone();
            crate::sdr_output::configure(state, &tuning);
        }

        wm_hdr::gpu::invalidate_shadows(state);
        state.announce_output_color();
    }
}

pub fn sync_per_output_hdr(state: &mut State, settings: &Settings) {
    if state.hdr.per_output.is_none() {
        return;
    }

    if state.outputs.iter().any(|output| output.hdr) {
        if state.render.output_color.is_none() {
            let pixels = Pixels::Memory(vec![0; state.w as usize * state.h as usize].into());
            start_with_target(state, settings.clone(), pixels);
        }
    } else if output_color::stop(state).is_some() {
        state.set_output_color(Default::default());
        output_color::start_sdr(state, settings.clone());
        state.dirty.add(state.bounds());
    }
}
