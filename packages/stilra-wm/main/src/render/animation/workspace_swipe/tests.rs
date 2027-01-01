use crate::prelude::*;
use wm_core::{config::Config, keymap::Mods};

#[stilra_unit::test]
fn only_a_workspace_that_opens_on_this_monitor_slides_in() {
    let (harness, _client) = crate::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    state.add_outputs(1);
    state.set_output_scales(None, &[], Default::default(), true);
    let config = "output WM-2 {\n workspaces = 2 3\n}\n";
    let config = Config::parse(config, Mods::SUPER).unwrap();
    state.reload_outputs(&config);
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
