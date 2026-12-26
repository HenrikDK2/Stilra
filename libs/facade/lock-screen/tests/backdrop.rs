//! The login screen's backdrop: the frame a session published, else the configured setting.

use std::{
    fs,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::Path,
};

use stilra_image_api::{Image, Mode};
use stilra_image_wallpaper::published;
use stilra_lock_screen::wallpaper::{Configured, Wallpaper};
use stilra_test::Sandbox;

fn configure(home: &Path, block: &str) {
    let config = home.join(".config/stilra");
    fs::create_dir_all(&config).unwrap();
    fs::write(
        config.join("config"),
        format!("wallpaper {{\n{block}\n}}\n"),
    )
    .unwrap();
}

fn solid(wallpaper: &mut Wallpaper) -> Option<u32> {
    let image = wallpaper.backdrop(&[], (8, 8))?;
    ((image.width, image.height) == (1, 1)).then(|| image.pixels[0])
}

fn frame(color: u32, size: (usize, usize)) -> Image {
    Image {
        width: size.0,
        height: size.1,
        pixels: vec![color; size.0 * size.1],
    }
}

/// Store a frame as the backdrop service does: 0700 account directory, 0600 file.
fn store(directory: &Path, uid: u32, output: &str, image: &Image) {
    let account = directory.join(uid.to_string());
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&account)
        .unwrap();
    let bytes = published::encode(image).unwrap();
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(account.join(output))
        .unwrap();
    std::io::Write::write_all(&mut file, &bytes).unwrap();
}

#[test]
fn default_and_solid_settings_show_the_color() {
    let sandbox = Sandbox::new("greeter-backdrop-solid");
    let home = sandbox.path();
    let uid = fs::metadata(home).unwrap().uid();

    for (block, color) in [
        ("", published::DEFAULT_COLOR),
        ("path = @default", published::DEFAULT_COLOR),
        (
            "path = ~/missing.png\ncolor = #102030\npath = @default\ncolor = @default",
            published::DEFAULT_COLOR,
        ),
        ("color = @default\ncolor = #405060", 0x40_50_60),
        ("path = @default\ncolor = #102030", 0x10_20_30),
        (
            "path = ~/missing.png\nmode = solid\ncolor = #405060",
            0x40_50_60,
        ),
    ] {
        configure(home, block);
        let mut wallpaper = Wallpaper::load(Some(home)).expect(block);
        assert_eq!(solid(&mut wallpaper), Some(color | 0xff00_0000), "{block}");
        let mut confined = Wallpaper::load_for_account(Some(home), uid).expect(block);
        assert_eq!(solid(&mut confined), Some(color | 0xff00_0000), "{block}");
    }
}

#[test]
fn published_frames_are_chosen_per_output() {
    let sandbox = Sandbox::new("greeter-backdrop-published");
    let directory = sandbox.path().join("backdrops");
    let uid = stilra_sys::peercred::effective_uid();
    store(&directory, uid, "DP-1", &frame(0xff11_2233, (4, 2)));
    store(&directory, uid, "HDMI-A-1", &frame(0xff44_5566, (2, 2)));

    let mut wallpaper = Wallpaper::load_published(&directory, uid).unwrap();
    assert!(wallpaper.is_published());
    let pick = |wallpaper: &mut Wallpaper, names: &[&str], size| {
        let names: Vec<_> = names.iter().map(|&name| name.to_owned()).collect();
        wallpaper.backdrop(&names, size).unwrap().pixels[0]
    };
    assert_eq!(pick(&mut wallpaper, &["HDMI-A-1"], (4, 2)), 0xff44_5566);
    assert_eq!(pick(&mut wallpaper, &["eDP-1"], (2, 2)), 0xff44_5566);
    assert_eq!(pick(&mut wallpaper, &[], (9, 9)), 0xff11_2233);
    let by_connector = ["ACM_42-DP-1", "ACM_42", "DP-1"];
    assert_eq!(pick(&mut wallpaper, &by_connector, (2, 2)), 0xff11_2233);

    // Nothing published for another account, and a frame another account owns is refused.
    assert!(Wallpaper::load_published(&directory, uid + 1).is_none());
}

#[test]
fn hostile_store_entries_are_not_read() {
    let sandbox = Sandbox::new("greeter-backdrop-hostile");
    let directory = sandbox.path().join("backdrops");
    let uid = stilra_sys::peercred::effective_uid();
    store(&directory, uid, "DP-1", &frame(0xff11_2233, (2, 2)));
    let file = directory.join(uid.to_string()).join("DP-1");

    // Readable by others: refused.
    fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();
    assert!(Wallpaper::load_published(&directory, uid).is_none());

    // Truncated: refused.
    fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
    let bytes = fs::read(&file).unwrap();
    fs::write(&file, &bytes[..bytes.len() - 1]).unwrap();
    assert!(Wallpaper::load_published(&directory, uid).is_none());

    // A link in place of the frame: refused.
    fs::remove_file(&file).unwrap();
    let elsewhere = sandbox.path().join("elsewhere");
    fs::write(&elsewhere, &bytes).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &file).unwrap();
    assert!(Wallpaper::load_published(&directory, uid).is_none());
}

#[test]
fn a_switched_off_wallpaper_hides_the_configured_picture() {
    let sandbox = Sandbox::new("greeter-backdrop-off");
    let home = sandbox.path();
    let uid = fs::metadata(home).unwrap().uid();
    fs::write(home.join("a.ppm"), b"P3 1 1 255 255 0 0").unwrap();
    let block = "wallpaper {\n path = ~/a.ppm\n color = #405060\n}\n";
    let config = home.join(".config/stilra/config");
    fs::create_dir_all(config.parent().unwrap()).unwrap();

    for (source, color) in [
        (
            format!("wallpaper = off\n{block}"),
            published::DEFAULT_COLOR,
        ),
        (
            format!("wallpaper = off\nwallpaper = on\n{block}"),
            0xff_00_00,
        ),
        // Only the top-level switch counts.
        (
            format!("panel {{\n wallpaper = off\n}}\n{block}"),
            0xff_00_00,
        ),
    ] {
        fs::write(&config, &source).unwrap();
        let mut wallpaper = Wallpaper::load_for_account(Some(home), uid).expect(&source);
        assert_eq!(solid(&mut wallpaper), Some(color | 0xff00_0000), "{source}");
    }
}

#[test]
fn settings_resolve_like_the_desktop() {
    let home = Path::new("/home/alice");
    let parse =
        |block: &str| Configured::parse(&format!("wallpaper {{\n{block}\n}}\n"), Some(home));

    for (value, path) in [
        ("~", "/home/alice"),
        ("~/a.png", "/home/alice/a.png"),
        ("a.png", "/home/alice/a.png"),
        ("/srv/a.png", "/srv/a.png"),
    ] {
        let configured = parse(&format!("path = {value}"));
        assert_eq!(configured.path.as_deref(), Some(Path::new(path)), "{value}");
        assert_eq!((configured.mode, configured.color), (Mode::Fill, None));
    }

    // A setting the desktop would refuse keeps the one before it.
    let configured = parse("mode = fit\nmode = wide\ncolor = #102030\ncolor = blueish");
    assert_eq!(
        (configured.mode, configured.color),
        (Mode::Fit, Some(0x10_20_30))
    );
    assert_eq!(parse("path = a.png\nmode = solid").path, None);
}

#[test]
fn a_block_for_one_monitor_overrides_the_shared_wallpaper() {
    let source = "wallpaper \"ACM Wide 42\" {\n mode = tile\n}\nwallpaper DP-1 {\n path = b.png\n mode = fit\n}\nwallpaper {\n path = a.png\n color = #102030\n}\n";
    let home = Path::new("/home/alice");
    let settings = |connector, description| {
        let monitor = Configured::for_monitor(source, Some(home), connector, description);
        assert_eq!(monitor.color, Some(0x10_20_30));
        (monitor.path.unwrap(), monitor.mode)
    };
    assert_eq!(settings("DP-2", ""), (home.join("a.png"), Mode::Fill));
    assert_eq!(settings("DP-1", ""), (home.join("b.png"), Mode::Fit));
    assert_eq!(
        settings("DP-1", "ACM Wide 42"),
        (home.join("b.png"), Mode::Tile)
    );
}

#[test]
fn wallpaper_resets_apply_per_setting_in_monitor_order() {
    let source = r#"
wallpaper "ACM Wide 42" {
    mode = @default
    color = @default
}
wallpaper DP-1 {
    mode = solid
    color = #102030
}
wallpaper DP-2 {
    path = @default
    mode = @default
    mode = tile
    color = @default
    color = #405060
}
wallpaper {
    path = ~/a.png
    mode = fit
    color = #abcdef
}
"#;
    let home = Path::new("/home/alice");
    let settings = |port, monitor| Configured::for_monitor(source, Some(home), port, monitor);
    let shared = Configured::parse(source, Some(home));
    assert_eq!(settings("DP-3", ""), shared);
    assert_eq!(shared.mode, Mode::Fit);
    assert_eq!(shared.color, Some(0xab_cd_ef));
    assert_eq!(shared.path, Some(home.join("a.png")));

    let port = settings("DP-1", "");
    assert_eq!(
        (port.path, port.mode, port.color),
        (None, Mode::Solid, Some(0x10_20_30))
    );
    let reset = settings("DP-1", "ACM Wide 42");
    assert_eq!(reset.path, shared.path);
    assert_eq!(reset.mode, Mode::Fill);
    assert_eq!(reset.color, Some(published::DEFAULT_COLOR));
    let explicit = settings("DP-2", "");
    assert_eq!(
        (explicit.path, explicit.mode, explicit.color),
        (None, Mode::Tile, Some(0x40_50_60))
    );
}
