//! Changing the output size or the output set while running (headless outputs
//! added at startup, a KMS output that comes back on another monitor).
use super::{OutputEffects, hotplug::take_output, scale::sync_output_gap_scales};
use crate::State;
use crate::output_globals::announce_scale;
use wm_capture_ops::share::actions::ShareActions as _;
use wm_commit_intake::cursor_surface::follow_cursor_scale;
use wm_core_api::damage::Damage;
use wm_core_api::pixels::PixelStorage;
use wm_desktop_model::focus::ConnectedMonitor;
use wm_ops_base::session::notice::SessionNoticeState as _;
use wm_output::outputs;
use wm_render::views::ViewsState as _;
use wm_window::outputs::trace_outputs;

pub fn frame_bytes(state: &State) -> usize {
    state.w as usize * state.h as usize * 4
}

/// Places outputs in the logical space and the canvas, and reallocates
/// the canvas when its size changed.
/// Returns whether the canvas has another size now.
pub fn repack_outputs(state: &mut State) -> bool {
    outputs::place_in_row(&mut state.outputs);
    let (w, h) = outputs::pack(&mut state.outputs);
    let resized = (w, h) != (state.w, state.h);

    if resized {
        resize_canvas(state, w, h);
    }

    state.place_views();

    state.scale = state.outputs[0].scale;
    follow_cursor_scale(state);

    resized
}

fn resize_canvas(state: &mut State, w: i32, h: i32) {
    // Reads the old canvas size, so it runs before that changes.
    state.capture_canvas_changed();

    state.w = w;
    state.h = h;
    // Capture readback reallocates the frame at the new size on demand.
    state.frame = PixelStorage::default();

    if let Some(output) = &mut state.render.output_color {
        output.resize_memory(w, h);
    }

    state.direct.presented = None;
    state.dirty = Damage::new(w, h);

    for surface in &mut state.surfaces {
        surface.damage = Damage::new(w, h);
    }

    // Notice banners are placed for the old size.
    state.overlays.banner = None;
    state.overlays.notice.previous = None;

    let x = state.pointer.hover.position.0.clamp(0.0, f64::from(w - 1));
    let y = state.pointer.hover.position.1.clamp(0.0, f64::from(h - 1));
    state.pointer.hover.position = (x, y);
}

/// The KMS output came back, possibly on another monitor.
pub fn display_replaced<E: OutputEffects>(
    state: &mut State,
    id: u32,
    size: (i32, i32),
    refresh_mhz: i32,
) {
    // Of several outputs the display comes back with one; the others follow.
    let known = state.outputs.iter().position(|output| output.id == id);
    let output = &mut state.outputs[known.unwrap_or(0)];

    if output.native_size() == size && output.refresh_mhz == refresh_mhz {
        return;
    }

    output.refresh_mhz = refresh_mhz;
    output.set_native_size(size);
    state.consent.share.refresh_mhz = state.outputs[0].refresh_mhz as u32;
    if repack_outputs(state) {
        state.stop_direct_captures();
    }

    E::lock_outputs_changed(state);
    trace_outputs(state);
    outputs_changed::<E>(state);
}

/// Resends output state, damages the canvas, gives every output its
/// monitor and relayouts.
pub fn outputs_changed<E: OutputEffects>(state: &mut State) {
    damage_output_layout(state, state.bounds());
    refresh_output_layout::<E>(state);
}

pub fn damage_output_layout(state: &mut State, area: wm_core_api::layout::Rect) {
    state.dirty.add(area);
}

pub fn refresh_output_layout<E: OutputEffects>(state: &mut State) {
    announce_scale(state);
    sync_output_monitors::<E>(state);
    (state.arranger.full)(state);
}

/// Hands the connected outputs to the window model, which decides what each one shows.
/// Outputs it has no workspace for stay off.
pub fn sync_output_monitors<E: OutputEffects>(state: &mut State) {
    let left_out = connect_monitors(state);
    state.displays.dark.clear();

    if !left_out.is_empty() {
        while let Some(index) = state
            .outputs
            .iter()
            .position(|output| left_out.contains(&output.id))
        {
            let name = take_output::<E>(state, index);
            state.displays.dark.push(name);
        }

        repack_outputs(state);
        connect_monitors(state);

        // The banner is placed for the size the canvas has now.
        if let Some(message) = state.displays.dark_outputs() {
            state.show_notice(&message);
        }
    }

    sync_output_gap_scales(state);
    E::announce_primary_output(state);
}

/// Returns the ids of the outputs without a workspace.
fn connect_monitors(state: &mut State) -> Vec<u32> {
    let connected: Vec<_> = state
        .outputs
        .iter()
        .map(|output| ConnectedMonitor {
            id: output.id,
            area: output.canvas,
            logical: output.logical_rect(),
            workspaces: state
                .displays
                .monitors
                .of(output)
                .map(|settings| settings.workspaces)
                .unwrap_or_default(),
        })
        .collect();
    let rules = state.displays.monitors.rules(&state.outputs);

    state.model.connect_monitors(&connected, &rules)
}
