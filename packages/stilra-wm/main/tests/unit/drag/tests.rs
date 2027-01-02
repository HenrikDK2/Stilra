use wm::testing::internals::input::pointer::button::DragButtonState as _;
use wm_window::outputs::add_outputs;
use wm_window_ops::arrange::ArrangeState as _;
use wm_window_ops::drag::DragState as _;

use wm::testing::internals::output::output_scale::set_output_scales;

#[stilra_unit::test]
fn a_tile_on_the_monitor_without_focus_can_be_dragged() {
    let mut scene = wm::testing::scene::Scene::new(1);
    let state = &mut scene.state;
    add_outputs(state, 1);
    set_output_scales(state, None, &[], Default::default(), true);
    let index = scene.surface(0, 4);
    let state = &mut scene.state;
    let id = state.surfaces[index].id;
    state.surfaces[index].mapped = true;
    state.surfaces[index].x.window = Some(1);
    state.model.focus_monitor(1);
    state.model.insert_with_geometry(id, None, None);
    state.arrange();
    let tile = state.model.rect(id).unwrap();
    state.model.focus_monitor(0);

    // Without focus-follows-mouse the pointer gets there and the focus does not.
    state.pointer.hover.position = (f64::from(tile.x + 50), f64::from(tile.y + 50));
    state.start_interactive(id, 272, false, true);
    let before = state.model.rect(id).unwrap();
    state.drag_motion(tile.x + 80, tile.y + 90);
    let after = state.model.rect(id).unwrap();
    assert_eq!((after.x - before.x, after.y - before.y), (30, 40));
}

#[stilra_unit::test]
fn a_window_follows_the_pointer_onto_another_monitor() {
    let mut scene = wm::testing::scene::Scene::new(1);
    add_outputs(&mut scene.state, 1);
    set_output_scales(&mut scene.state, None, &[], Default::default(), true);
    let index = scene.surface(0, 4);
    let state = &mut scene.state;
    let id = state.surfaces[index].id;
    state.surfaces[index].mapped = true;
    state.surfaces[index].x.window = Some(1);
    let float = wm_core::layout::Rect::new(20, 20, 60, 40);
    state.model.insert_with_geometry(id, None, Some(float));
    state.arrange();
    let start = state.model.rect(id).unwrap();
    let right = state.outputs[1].canvas;

    state.pointer.hover.position = (f64::from(start.x + 5), f64::from(start.y + 5));
    state.start_interactive(id, 272, false, true);
    state.drag_motion(right.x + 105, start.y + 5);
    assert_eq!(state.model.rect(id).unwrap().x, right.x + 100);
    // It never leaves both monitors.
    state.drag_motion(right.x + right.w + 500, start.y + 5);
    assert_eq!(state.model.rect(id).unwrap().x, right.x + right.w - 32);
    state.drag_motion(right.x + 105, start.y + 5);

    state.drag_button(272, false);
    assert_eq!(state.model.window_monitor(id), Some(1));
    assert_eq!(state.model.rect(id).unwrap().x, right.x + 100);
}
