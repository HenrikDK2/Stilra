use super::*;
use wm_core::layout::Rect;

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
    let (harness, _client) = crate::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    state.monitors_connected(&[monitor(1, "eDP-1")]);
    state.model.insert_with_geometry(7, None, None);
    assert_eq!(names(&state), ["eDP-1"]);

    state.monitors_connected(&[monitor(1, "eDP-1"), monitor(3, "DP-2"), monitor(2, "DP-1")]);
    assert_eq!(
        names(&state),
        ["eDP-1", "DP-1", "DP-2"],
        "in the order of ids"
    );
    assert_eq!(state.bounds(), Rect::new(0, 0, 3 * 1280, 720));
    let window = state.model.rect(7).unwrap();

    state.monitors_connected(&[monitor(1, "eDP-1"), monitor(2, "HDMI-A-1")]);
    assert_eq!(names(&state), ["eDP-1", "HDMI-A-1"]);
    assert_eq!(
        state.model.rect(7),
        Some(window),
        "other monitors do not move it"
    );

    // Pulled out one by one, the last output stays for the windows.
    state.monitors_connected(&[monitor(2, "HDMI-A-1")]);
    state.monitors_connected(&[]);
    assert_eq!(names(&state), ["HDMI-A-1"]);
    assert!(!state.outputs[0].connected);

    // Its workspace was on the first monitor; the last one can show it.
    state.model.switch(0);
    let kept = state.model.rect(7).unwrap();
    assert_eq!(kept.clip(state.bounds()), kept);

    state.monitors_connected(&[monitor(1, "eDP-1")]);
    assert_eq!(names(&state), ["eDP-1"], "another monitor takes its place");
}

/// A monitor turned off in the config stays off however often it is plugged in.
#[stilra_unit::test]
fn a_disabled_monitor_stays_off_when_plugged_in() {
    let (harness, _client) = crate::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    let config = "output DP-1 {\n  enabled = no\n}\n";
    let config = Config::parse(config, wm_core::keymap::Mods::SUPER).unwrap();
    state.reload_outputs(&config);

    for _ in 0..2 {
        state.monitors_connected(&[monitor(1, "eDP-1"), monitor(2, "DP-1")]);
        assert_eq!(names(&state), ["eDP-1"]);
        state.monitors_connected(&[monitor(1, "eDP-1")]);
        assert_eq!(names(&state), ["eDP-1"]);
    }
}
