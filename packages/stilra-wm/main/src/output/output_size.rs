//! Changing the output size or the output set while running (headless outputs
//! added at startup, a KMS output that comes back on another monitor).

use super::outputs;
use crate::capture::jobs::CaptureJobsDone as _;
use crate::capture::share::ShareActions as _;
use crate::handlers::desktop::panel::primary::PanelPrimaryState as _;
use crate::handlers::output::globals::announce_scale;
use crate::handlers::session_lock::presented::lock_outputs_changed;
use crate::output::hotplug::take_output;
use crate::output::output_scale::follow_cursor_scale;
use crate::output::output_scale::sync_output_gap_scales;
use crate::output::outputs::trace_outputs;
use crate::render::Damage;
use crate::render::views::ViewsState as _;
use crate::session::notice::SessionNoticeState as _;
use crate::state::PixelStorage;
use crate::state::State;
use crate::state::access::AccessState as _;
use crate::state::arrange::ArrangeState as _;
use wm_core::focus::ConnectedMonitor;

pub(crate) fn frame_bytes(state: &State) -> usize {
    state.w as usize * state.h as usize * 4
}

/// Places outputs in the logical space and the canvas, and reallocates
/// the canvas when its size changed.
/// Returns whether the canvas has another size now.
pub(super) fn repack_outputs(state: &mut State) -> bool {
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
pub(crate) fn display_replaced(state: &mut State, id: u32, size: (i32, i32), refresh_mhz: i32) {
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

    lock_outputs_changed(state);
    trace_outputs(state);
    outputs_changed(state);
}

/// Resends output state, damages the canvas, gives every output its
/// monitor and relayouts.
pub(super) fn outputs_changed(state: &mut State) {
    damage_output_layout(state, state.bounds());
    refresh_output_layout(state);
}

pub(super) fn damage_output_layout(state: &mut State, area: wm_core::layout::Rect) {
    state.dirty.add(area);
}

pub(super) fn refresh_output_layout(state: &mut State) {
    announce_scale(state);
    sync_output_monitors(state);
    state.arrange();
}

/// Hands the connected outputs to the window model, which decides what each one shows.
/// Outputs it has no workspace for stay off.
pub(crate) fn sync_output_monitors(state: &mut State) {
    let left_out = connect_monitors(state);
    state.displays.dark.clear();

    if !left_out.is_empty() {
        while let Some(index) = state
            .outputs
            .iter()
            .position(|output| left_out.contains(&output.id))
        {
            let name = take_output(state, index);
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
    state.announce_primary_output();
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

/// Another monitor can be connected while another console shows.
#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn a_replaced_display_keeps_its_windows_and_pointer_on_screen() {
    let (harness, _client) = crate::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    display_replaced(&mut state, 1, (1920, 1080), 60_000);
    state.model.insert_with_geometry(7, None, None);
    state.model.insert_with_geometry(8, None, None);
    let corner = wm_core::layout::Rect::new(1500, 800, 400, 250);
    assert!(state.model.set_float(8, true, corner));
    state.arrange();
    state.pointer.hover.position = (1900.0, 1070.0);
    let before = state.model.rect(7).unwrap();
    assert!(before.w > 1280, "the window fills the first display");

    state.dirty.clear();
    display_replaced(&mut state, 1, (1280, 720), 144_000);
    let bounds = wm_core::layout::Rect::new(0, 0, 1280, 720);
    assert_eq!(state.bounds(), bounds);
    assert_eq!(state.outputs[0].native_size(), (1280, 720));
    assert_eq!(state.outputs[0].refresh_mhz, 144_000);
    for window in [7, 8] {
        let after = state.model.rect(window).unwrap();
        assert_eq!(after.clip(bounds), after, "window {window}");
    }
    assert_eq!(state.pointer.hover.position, (1279.0, 719.0));
    assert_eq!(state.dirty.iter().next(), Some(bounds));

    // The same display changes nothing.
    state.dirty.clear();
    display_replaced(&mut state, 1, (1280, 720), 144_000);
    assert!(state.dirty.is_empty());
}
