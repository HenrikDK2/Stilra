//! The login screen's backdrop: the frame a session published, else the configured setting.

use std::{
    fs,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::Path,
};

use stilra_image::{Image, published};
use stilra_lock_screen::wallpaper::Wallpaper;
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
    let image = wallpaper.backdrop(None, (8, 8))?;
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
    let pick = |wallpaper: &mut Wallpaper, output, size| {
        wallpaper.backdrop(output, size).unwrap().pixels[0]
    };
    assert_eq!(pick(&mut wallpaper, Some("HDMI-A-1"), (4, 2)), 0xff44_5566);
    assert_eq!(pick(&mut wallpaper, Some("eDP-1"), (2, 2)), 0xff44_5566);
    assert_eq!(pick(&mut wallpaper, None, (9, 9)), 0xff11_2233);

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
