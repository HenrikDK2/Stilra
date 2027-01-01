#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

fn options(source: &str) -> Options {
    Options(config_changes(source).unwrap())
}

#[test]
fn a_block_for_one_monitor_overrides_single_settings_of_the_shared_one() {
    let options = options(
        "wallpaper DP-1 {\n mode = tile\n}\nwallpaper \"ACM Wide 42\" {\n color = #102030\n mode = center\n}\nwallpaper {\n path = /a.png\n mode = fit\n}\n",
    );
    let shared = options.settings("DP-2", "ACM Wide 43");
    assert_eq!(shared.path.as_deref(), Some("/a.png".as_ref()));
    assert!(shared.mode == Mode::Fit && shared.color == DEFAULT_COLOR);

    let port = options.settings("DP-1", "ACM Wide 43");
    assert!(port.path == shared.path && port.mode == Mode::Tile);

    let monitor = options.settings("DP-1", "ACM Wide 42");
    assert!(monitor.path == shared.path && monitor.mode == Mode::Center);
    assert_eq!(monitor.color, 0x10_20_30);
}

#[test]
fn explicit_defaults_reset_each_layer_but_missing_keys_inherit() {
    let source = r#"
wallpaper "ACM Wide 42" {
    mode = @default
    color = @default
    order = @default
    transition = @default
    duration = @default
}
wallpaper DP-1 {
    path = @default
    interval = @default
    mode = center
}
wallpaper {
    path = /shared
    mode = fit
    color = #102030
    interval = 3s
    order = sorted
    transition = slide
    duration = 1s
}
"#;
    let layered = options(source);
    let shared = layered.settings("DP-2", "");
    assert_eq!(shared.path.as_deref(), Some("/shared".as_ref()));
    assert_eq!(shared.interval, 3_000_000_000);
    assert!(shared.mode == Mode::Fit);
    let port = layered.settings("DP-1", "");
    assert!(port.path.is_none() && port.interval == 0);
    assert!(port.mode == Mode::Center && port.color == 0x10_20_30);
    assert!(port.sorted && port.effect == Effect::Slide && port.duration == 1_000_000_000);

    let defaults = Settings::defaults();
    let reset = layered.settings("DP-1", "ACM Wide 42");
    assert_eq!(reset.path, defaults.path);
    assert_eq!(reset.interval, defaults.interval);
    assert!(reset.mode == defaults.mode && reset.color == defaults.color);
    assert!(reset.sorted == defaults.sorted && reset.effect == defaults.effect);
    assert_eq!(reset.duration, defaults.duration);
}

#[test]
fn shared_reset_obeys_file_order_and_only_config_reserves_default() {
    let settings = options(
        "wallpaper {\npath = /a\npath = @default\ninterval = 3s\ninterval = @default\nmode = @default\nmode = tile\n}\n",
    ).settings("DP-1", "");
    assert!(settings.path.is_none() && settings.interval == 0 && settings.mode == Mode::Tile);
    assert!(config_changes("wallpaper {\nunknown = @default\n}").is_err());
    let Parsed::Change(image) = parse_option("--image", "@default".into()).unwrap() else {
        panic!("expected an image path");
    };

    let mut cli = Settings::defaults();
    cli.apply(&image);
    assert_eq!(cli.path.as_deref(), Some("@default".as_ref()));
}

#[test]
fn compositor_resets_override_the_shared_arguments_after_loading_the_file() {
    let mut combined =
        config_changes("wallpaper DP-1 {\npath = @default\ninterval = @default\n}").unwrap();
    let mut args = vec![
        "--config",
        "desktop.conf",
        "--image",
        "/a",
        "--mode",
        "tile",
        "--color",
        "#102030",
        "--interval",
        "3s",
        "--order",
        "sorted",
        "--transition",
        "slide",
        "--duration",
        "1s",
        "--output",
        "DP-1",
    ];
    for key in [
        "path",
        "mode",
        "color",
        "interval",
        "order",
        "transition",
        "duration",
    ] {
        args.extend(["--reset", key]);
    }

    let (path, Options(changes)) =
        Options::command_line(args.into_iter().map(OsString::from)).unwrap();
    assert_eq!(path.as_deref(), Some("desktop.conf".as_ref()));
    combined.extend(changes);

    let options = Options(combined);
    let own = options.settings("DP-1", "");
    assert!(own.path.is_none() && own.interval == 0);
    assert_eq!(own.color, DEFAULT_COLOR);
    assert!(own.mode == Mode::Fill && !own.sorted);
    assert!(own.effect == Effect::Fade && own.duration == DEFAULT_DURATION_NS);

    let shared = options.settings("DP-2", "");
    assert_eq!(shared.path.as_deref(), Some("/a".as_ref()));
    assert_eq!(shared.interval, 3_000_000_000);
    assert!(shared.sorted && shared.mode == Mode::Tile);
    assert!(Options::command_line(["--reset", "output"].into_iter().map(OsString::from)).is_err());
    assert!(config_changes("wallpaper {\nreset = path\n}").is_err());
}
