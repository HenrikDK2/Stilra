use wm::internals::output::hotplug::monitors_connected;
use wm::internals::output::settings::reload_outputs;
use wm_core::config::Config;
use wm_core::layout::Rect;
use wm_dispatch_base::output_cycle::hotplug::Connected;
use wm_state::State;
use wm_window_ops::arrange::ArrangeState as _;

fn monitor(id: u32, name: &str) -> Connected {
    Connected {
        id,
        name: name.into(),
        description: format!("ACM Wide {id}"),
        size: (1280, 720),
        refresh_mhz: 60_000,
    }
}

fn names(state: &State) -> Vec<&str> {
    state.outputs.iter().map(|output| &*output.name).collect()
}

/// Plugs in a dock with two monitors, moves one to another connector and pulls both out.
#[stilra_unit::test]
fn outputs_follow_the_monitors_that_are_connected() {
    let (harness, _client) = stilra_journey::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    monitors_connected(&mut state, &[monitor(1, "eDP-1")]);
    state.model.insert_with_geometry(7, None, None);
    assert_eq!(names(&state), ["eDP-1"]);

    monitors_connected(
        &mut state,
        &[monitor(1, "eDP-1"), monitor(3, "DP-2"), monitor(2, "DP-1")],
    );
    assert_eq!(
        names(&state),
        ["eDP-1", "DP-1", "DP-2"],
        "in the order of ids"
    );
    assert_eq!(state.bounds(), Rect::new(0, 0, 3 * 1280, 720));
    let window = state.model.rect(7).unwrap();

    monitors_connected(&mut state, &[monitor(1, "eDP-1"), monitor(2, "HDMI-A-1")]);
    assert_eq!(names(&state), ["eDP-1", "HDMI-A-1"]);
    assert_eq!(
        state.model.rect(7),
        Some(window),
        "other monitors do not move it"
    );

    // Pulled out one by one, the last output stays for the windows.
    monitors_connected(&mut state, &[monitor(2, "HDMI-A-1")]);
    monitors_connected(&mut state, &[]);
    assert_eq!(names(&state), ["HDMI-A-1"]);
    assert!(!state.outputs[0].connected);

    // Its workspace was on the first monitor; the last one can show it.
    state.model.switch(0);
    let kept = state.model.rect(7).unwrap();
    assert_eq!(kept.clip(state.bounds()), kept);

    monitors_connected(&mut state, &[monitor(1, "eDP-1")]);
    assert_eq!(names(&state), ["eDP-1"], "another monitor takes its place");
}

/// A monitor turned off in the config stays off however often it is plugged in.
#[stilra_unit::test]
fn a_disabled_monitor_stays_off_when_plugged_in() {
    let (harness, _client) = stilra_journey::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    let config = "output DP-1 {\n  enabled = no\n}\n";
    let config = Config::parse(config, wm_core::keymap::Mods::SUPER).unwrap();
    reload_outputs(&mut state, &config);

    for _ in 0..2 {
        monitors_connected(&mut state, &[monitor(1, "eDP-1"), monitor(2, "DP-1")]);
        assert_eq!(names(&state), ["eDP-1"]);
        monitors_connected(&mut state, &[monitor(1, "eDP-1")]);
        assert_eq!(names(&state), ["eDP-1"]);
    }
}

#[stilra_unit::test]
fn a_returning_monitor_uses_its_new_connectors_layout_on_first_announcement() {
    let (harness, _client) = stilra_journey::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    let config = Config::parse(
        "output DP-1 {\n scale = 1.25\n position = 1000,0\n}\n\
         output DP-2 {\n scale = 2\n position = 0,900\n}\n",
        wm_core::keymap::Mods::SUPER,
    )
    .unwrap();
    reload_outputs(&mut state, &config);
    monitors_connected(&mut state, &[monitor(1, "eDP-1"), monitor(2, "DP-1")]);
    assert_eq!(
        state.outputs[1].scale,
        wm_output::scale::Scale::from_120(150)
    );
    monitors_connected(&mut state, &[monitor(1, "eDP-1")]);
    monitors_connected(&mut state, &[monitor(1, "eDP-1"), monitor(2, "DP-2")]);

    let returned = &state.outputs[1];
    assert_eq!(returned.id, 2);
    assert_eq!(returned.scale, wm_output::scale::Scale::from_120(240));
    assert_eq!(returned.configured_position, Some((0, 900)));
}

/// The only monitor is swapped for another one, or turned off and on by its button.
#[stilra_unit::test]
fn the_only_monitor_can_drop_and_return_or_be_swapped() {
    let (harness, _client) = stilra_journey::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    monitors_connected(&mut state, &[monitor(1, "DP-1")]);
    state.model.switch(1);
    state.model.insert_with_geometry(7, None, None);
    state.model.switch(0);
    state.model.insert_with_geometry(8, None, None);
    state.arrange();
    let seen = |state: &State| {
        let rects = [7, 8].map(|id| state.model.rect(id));
        (state.model.workspace_on(0), state.model.current(), rects)
    };
    let before = seen(&state);

    monitors_connected(&mut state, &[]);
    assert_eq!(names(&state), ["DP-1"], "programs keep their output");
    assert_eq!(seen(&state), before);
    monitors_connected(&mut state, &[monitor(1, "DP-1")]);
    assert_eq!(names(&state), ["DP-1"]);
    assert_eq!(seen(&state), before);

    monitors_connected(&mut state, &[]);
    monitors_connected(&mut state, &[monitor(2, "DP-1")]);
    assert_eq!(seen(&state), before, "another monitor");
}
