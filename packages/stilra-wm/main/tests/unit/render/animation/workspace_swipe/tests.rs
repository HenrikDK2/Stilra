use wm::testing::internals::output::output_scale::set_output_scales;
use wm::testing::internals::output::settings::reload_outputs;
use wm_anim::workspace_swipe::AnimationWorkspaceSwipeState as _;
use wm_core::{config::Config, keymap::Mods};
use wm_window::outputs::add_outputs;

#[stilra_unit::test]
fn only_a_workspace_that_opens_on_this_monitor_slides_in() {
    let (harness, _client) = wm::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    add_outputs(&mut state, 1);
    set_output_scales(&mut state, None, &[], Default::default(), true);
    let config = "output WM-2 {\n workspaces = 2 3\n}\n";
    let config = Config::parse(config, Mods::SUPER).unwrap();
    reload_outputs(&mut state, &config);
    assert_eq!(state.model.focused_monitor(), 0);
    assert_eq!(state.model.active_workspace(), 0);

    state.preview_workspace(3, -50.0);
    assert!(state.render.anim.swipe.active(), "workspace 4 is free");
    state.preview_workspace(2, -50.0);
    assert!(
        !state.render.anim.swipe.active(),
        "workspace 3 opens on WM-2"
    );
}
