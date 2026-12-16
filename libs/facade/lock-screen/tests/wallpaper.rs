//! The greeter reads wallpapers with its own privileges before sign-in.

use std::{
    fs,
    os::unix::fs::{MetadataExt, symlink},
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

use stilra_lock_screen::wallpaper::Wallpaper;
use stilra_test::Sandbox;

fn ppm(width: usize, height: usize, body: bool) -> Vec<u8> {
    let mut bytes = format!("P6\n{width} {height}\n255\n").into_bytes();

    if body {
        bytes.resize(bytes.len() + width * height * 3, 120);
    }

    bytes
}

fn configure(home: &Path, path: &str) {
    let config = home.join(".config/stilra");
    fs::create_dir_all(&config).unwrap();
    fs::write(
        config.join("config"),
        format!("wallpaper {{\n path = {path}\n}}\n"),
    )
    .unwrap();
}

fn owner(home: &Path) -> u32 {
    fs::metadata(home).unwrap().uid()
}

fn load(home: &Path, uid: u32) -> bool {
    Wallpaper::load_for_account(Some(home), uid).is_some()
}

#[test]
fn owned_picture_inside_home_loads() {
    let sandbox = Sandbox::new("greeter-wallpaper-ok");
    let home = sandbox.path();
    fs::write(home.join("a.ppm"), ppm(2, 2, true)).unwrap();
    configure(home, "~/a.ppm");

    assert!(load(home, owner(home)));
    assert!(Wallpaper::load(Some(home)).is_some());
}

#[test]
fn file_of_another_account_is_rejected_in_the_greeter_only() {
    let sandbox = Sandbox::new("greeter-wallpaper-owner");
    let home = sandbox.path();
    fs::write(home.join("a.ppm"), ppm(2, 2, true)).unwrap();
    configure(home, "~/a.ppm");

    assert!(!load(home, owner(home) + 1));
    assert!(Wallpaper::load(Some(home)).is_some());
}

#[test]
fn links_and_paths_outside_home_are_rejected_in_the_greeter() {
    let sandbox = Sandbox::new("greeter-wallpaper-links");
    let outside = Sandbox::new("greeter-wallpaper-outside");
    let home = sandbox.create_dir("home");
    fs::write(outside.join("secret.ppm"), ppm(2, 2, true)).unwrap();
    symlink(outside.join("secret.ppm"), home.join("link.ppm")).unwrap();
    let uid = owner(&home);

    configure(&home, "~/link.ppm");
    assert!(!load(&home, uid));
    assert!(Wallpaper::load(Some(&home)).is_some());

    configure(&home, outside.join("secret.ppm").to_str().unwrap());
    assert!(!load(&home, uid));
}

#[test]
fn pipe_is_rejected_without_blocking() {
    let sandbox = Sandbox::new("greeter-wallpaper-fifo");
    let home = sandbox.path();
    assert!(
        Command::new("mkfifo")
            .arg(home.join("p.ppm"))
            .status()
            .unwrap()
            .success()
    );
    configure(home, "~/p.ppm");
    let start = Instant::now();

    assert!(!load(home, owner(home)));
    assert!(Wallpaper::load(Some(home)).is_none());
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn pipe_as_config_does_not_block() {
    let sandbox = Sandbox::new("greeter-config-fifo");
    let home = sandbox.path();
    fs::create_dir_all(home.join(".config/stilra")).unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(home.join(".config/stilra/config"))
            .status()
            .unwrap()
            .success()
    );
    let start = Instant::now();

    assert!(!load(home, owner(home)));
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn greeter_caps_source_pixels_but_the_account_does_not() {
    let sandbox = Sandbox::new("greeter-wallpaper-size");
    let home = sandbox.path();
    // 20 megapixels: within the general limit, above the greeter's 16 megapixels.
    fs::write(home.join("big.ppm"), ppm(5000, 4000, true)).unwrap();
    configure(home, "~/big.ppm");

    assert!(!load(home, owner(home)));
    assert!(Wallpaper::load(Some(home)).is_some());
}
