use wm::testing::internals::input::pointer::motion::PointerMotionState as _;
use wm::testing::internals::output::hotplug::apply_output_states;
use wm::testing::internals::output::output_scale::set_output_scales;
use wm::testing::internals::output::output_size::outputs_changed;
use wm_core::config::NamedOutput;
use wm_core::layout::Rect;
use wm_input_base::input::pointer::coalesce::CoalesceState as _;
use wm_state::State;
use wm_window::outputs::{add_outputs, output_at};
use wm_window_ops::arrange::ArrangeState as _;
use wm_window_ops::drag::DragState as _;

/// Three outputs side by side and what a config that turns off `names` says.
fn three_outputs() -> (wayland_server::Display<State>, State) {
    let (harness, _client) = wm::testing::PassHarness::new(false);
    let (display, mut state) = harness.into_parts();
    add_outputs(&mut state, 2);
    set_output_scales(&mut state, None, &[], Default::default(), true);
    (display, state)
}

fn off(state: &State, indices: &[usize]) -> Vec<NamedOutput> {
    indices
        .iter()
        .map(|&index| {
            let mut settings = NamedOutput::new(&state.outputs[index].name);
            settings.enabled = Some(false);
            settings
        })
        .collect()
}

/// The pointer as output id and offset on it.
fn pointer(state: &State) -> (u32, (f64, f64)) {
    let position = state.pointer.hover.position;
    let output = &state.outputs[output_at(state, position)];
    let (x, y) = (f64::from(output.canvas.x), f64::from(output.canvas.y));
    (output.id, (position.0 - x, position.1 - y))
}

#[stilra_unit::test]
fn the_pointer_stays_on_its_output_or_goes_to_the_nearest_with_the_focus() {
    let (_display, mut state) = three_outputs();
    let width = state.outputs[0].canvas.w;
    let all = [
        state.outputs[0].id,
        state.outputs[1].id,
        state.outputs[2].id,
    ];
    let first_off = off(&state, &[0]);
    let last_off = off(&state, &[2]);
    state.pointer.hover.position = (f64::from(width) + 30.0, 40.0);
    state.model.focus_monitor(1);

    // The output left of it goes and returns: every canvas position changes twice.
    assert!(apply_output_states(&mut state, &first_off));
    assert_eq!(pointer(&state), (all[1], (30.0, 40.0)));
    assert_eq!(state.model.focused_monitor(), 0);
    assert!(apply_output_states(&mut state, &[]));
    assert_eq!(pointer(&state), (all[1], (30.0, 40.0)));
    let ids: Vec<_> = state.outputs.iter().map(|output| output.id).collect();
    assert_eq!(ids, all, "outputs keep their order");
    assert_eq!(state.outputs[1].canvas.x, width, "and their place");

    // Its own output goes: the nearest one is on the left.
    state.pointer.hover.position = (f64::from(2 * width) + 30.0, 40.0);
    state.model.focus_monitor(2);
    assert!(apply_output_states(&mut state, &last_off));
    assert_eq!(pointer(&state), (all[1], (f64::from(width) - 1.0, 40.0)));
    assert_eq!(state.model.focused_monitor(), 1);
}

#[stilra_unit::test]
fn the_cursor_image_has_the_scale_of_the_output_it_is_on() {
    let (_display, mut state) = three_outputs();
    let mut large = NamedOutput::new(&state.outputs[1].name);
    large.scale_120 = Some(240);
    let named = [large];
    set_output_scales(&mut state, None, &named, Default::default(), false);
    let second = state.outputs[1].canvas;
    let scale = |state: &State| state.pointer.cursor.scale().units_120();
    assert_eq!(scale(&state), 120);

    state.motion(1, f64::from(second.x) + 30.0, 40.0);
    state.flush_motion();
    assert_eq!(scale(&state), 240);
    let second_off = off(&state, &[1]);
    assert!(apply_output_states(&mut state, &second_off));
    assert_eq!(scale(&state), 120, "on the nearest output");
}

/// Otherwise it is resampled for monitors that never show it, and has the wrong size when its
/// own returns.
#[stilra_unit::test]
fn a_hidden_window_keeps_its_scale_while_its_output_is_away() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    add_outputs(&mut state, 2);
    let named = [(1, 180), (2, 240)].map(|(index, scale): (usize, u32)| {
        let mut settings = NamedOutput::new(&state.outputs[index].name);
        settings.scale_120 = Some(scale);
        settings
    });
    set_output_scales(&mut state, None, &named, Default::default(), false);
    let id = state.surfaces[1].id;
    state.surfaces[1].mapped = true;
    state.model.focus_monitor(1);
    state.model.insert_with_geometry(id, None, None);
    let scale = |state: &mut State| {
        state.arrange();
        state.surfaces[1].scale.units_120()
    };
    assert_eq!(scale(&mut state), 180);

    let second_off = off(&state, &[1]);
    assert!(apply_output_states(&mut state, &second_off));
    assert_eq!(scale(&mut state), 180, "nothing shows it");
    state.model.focus_monitor(0);
    state.model.switch(1);
    assert_eq!(scale(&mut state), 120, "opened on the first output");
    state.model.switch(0);
    assert!(apply_output_states(&mut state, &[]));
    assert_eq!(scale(&mut state), 180);
}

#[stilra_unit::test]
fn a_window_held_over_an_output_that_goes_ends_up_on_its_own_monitor() {
    let (_display, mut state) = three_outputs();
    let width = state.outputs[0].canvas.w;
    let id = 7;
    let held = Rect::new(width + 100, 100, 200, 150);
    state
        .model
        .insert_with_geometry(id, None, Some(Rect::new(100, 100, 200, 150)));
    state.model.place(id, held);
    state.pointer.hover.position = (f64::from(width) + 150.0, 110.0);
    state.start_interactive(id, 272, false, false);
    assert!(state.drag.is_some());

    let middle = off(&state, &[1]);
    assert!(apply_output_states(&mut state, &middle));
    assert!(state.drag.is_none(), "the drag ended");
    assert_eq!(state.model.workspace_of(id), Some(0));
    let rect = state.model.rect(id).unwrap();
    assert!(rect.x + rect.w > 0 && rect.x < width, "reachable: {rect:?}");
    assert_eq!(state.model.window_monitor(id), Some(0));
}

#[stilra_unit::test]
fn an_eleventh_output_stays_off_and_the_banner_names_it() {
    let (_display, mut state) = three_outputs();
    add_outputs(&mut state, 9);
    outputs_changed(&mut state);
    assert_eq!(state.outputs.len(), 10);
    let dark: Vec<_> = state
        .displays
        .unplugged
        .iter()
        .map(|output| output.name.as_str())
        .collect();
    assert_eq!(dark, ["WM-11", "WM-12"]);
    assert!(state.overlays.banner.is_some());
    let message = state.displays.dark_outputs().unwrap();
    assert!(message.contains("WM-11, WM-12"), "{message}");
    let shown = (0..10).filter_map(|monitor| state.model.workspace_on(monitor));
    assert_eq!(shown.count(), 10);
}
