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
