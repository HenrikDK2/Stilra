//! A fullscreen window rules only the monitor it is on.
use super::locked::connected;
use super::*;
use wm::testing::internals::config::ConfigState as _;
use wm::testing::internals::output::hotplug::monitors_connected;
use wm_render::views::frame::ViewsFrameState as _;
use wm_window_ops::arrange::ArrangeState as _;

#[stilra_unit::test]
fn a_game_on_one_monitor_says_nothing_about_the_other() {
    let mut scene = Scene::new(1);
    let state = &mut scene.state;
    monitors_connected(state, &[connected(1, LEFT), connected(2, RIGHT)]);
    state.apply_policies(true, false, Default::default());
    state.split_views(&[1, 2]);

    // Another monitor follows the policy that was set before it came.
    state.in_view(2, |state| assert!(!state.direct.allow_tearing));
    state.apply_policies(false, false, Default::default());
    state.in_view(2, |state| assert!(state.direct.allow_tearing));

    let index = scene.surface(0, 4);
    let state = &mut scene.state;
    let game = state.surfaces[index].id;
    state.surfaces[index].mapped = true;
    state.model.switch(1);
    state.model.insert_with_geometry(game, None, None);
    state.model.set_fullscreen(game, true);
    // The focus goes elsewhere; the game keeps running.
    state.model.switch(0);
    state.arrange();

    let mut fullscreen = |output| state.in_view(output, |state| state.drawn_fullscreen());
    assert_eq!(fullscreen(1), None);
    assert_eq!(fullscreen(2), Some(game));
    assert_eq!(state.drawn_fullscreen(), Some(game));
}
