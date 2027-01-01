#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

/// A mode of `refresh` Hz with plain timings.
fn mode(width: u16, height: u16, refresh: u32) -> Mode {
    Mode {
        hdisplay: width,
        vdisplay: height,
        htotal: 1000,
        vtotal: 1000,
        clock: refresh * 1000,
        mode_type: if width == 2560 { 8 } else { 0 },
        ..Default::default()
    }
}

fn options(mode: &str) -> Options {
    let mut options = Options::default();
    let text = format!("output DP-1 {{\n mode = {mode}\n}}\n");
    let config =
        wm_settings::config::Config::parse(&text, wm_core_api::keymap::Mods::SUPER).unwrap();
    options.named = config.named_outputs;
    options
}

fn chosen(options: &Options, connector: &str) -> (u16, u16, f64) {
    let modes = [
        mode(2560, 1440, 60),
        mode(2560, 1440, 144),
        mode(1920, 1080, 60),
        mode(1920, 1080, 120),
    ];
    let mode = options.mode_of(connector, None, &modes).unwrap();
    (mode.hdisplay, mode.vdisplay, hz(&mode))
}

#[test]
fn a_monitor_runs_the_mode_of_its_config_block() {
    assert_eq!(chosen(&options("1920x1080@60"), "DP-1"), (1920, 1080, 60.));
    assert_eq!(
        chosen(&options("2560x1440@144"), "DP-1"),
        (2560, 1440, 144.)
    );
    assert_eq!(
        chosen(&options("1920x1080"), "DP-1"),
        (1920, 1080, 120.),
        "the best rate for the size"
    );
    assert_eq!(
        chosen(&options("1920x1080@60"), "DP-2"),
        (2560, 1440, 60.),
        "another monitor keeps its own choice"
    );
}

#[test]
fn a_mode_the_monitor_lacks_falls_back_to_its_own_choice() {
    assert_eq!(chosen(&options("3840x2160@60"), "DP-1"), (2560, 1440, 60.));
    assert_eq!(chosen(&options("1920x1080@75"), "DP-1"), (2560, 1440, 60.));
}

#[test]
fn the_command_line_wins() {
    let mut options = options("1920x1080@60");
    options.mode = Some("2560x1440@144".into());
    assert_eq!(chosen(&options, "DP-1"), (2560, 1440, 144.));
}
