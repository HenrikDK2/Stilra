use std::{env, fs, process::Command};
use wm_input::cursor_theme::Theme;

#[test]
fn xcursor_path_finds_user_themes_below_home() {
    if env::var_os("STILRA_TEST_CURSOR_HOME").is_some() {
        let image = Theme::from_env().load(&["left_ptr"]);
        assert_eq!(image.map(|cursor| cursor.pixels), Some(vec![0xff12_3456]));
        return;
    }

    let home = env::temp_dir().join(format!("cursor-home-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let cursors = home.join(".icons/Fixture/cursors");
    fs::create_dir_all(&cursors).unwrap();

    // Xcursor file with one 1×1 image at nominal size 24.
    let image = 0xfffd_0002;
    let words = [
        u32::from_le_bytes(*b"Xcur"),
        16,
        0x10000,
        1,
        image,
        24,
        28,
        36,
        image,
        24,
        1,
        1,
        1,
        0,
        0,
        0,
        0xff12_3456,
    ];
    let bytes: Vec<_> = words.into_iter().flat_map(u32::to_le_bytes).collect();
    fs::write(cursors.join("left_ptr"), bytes).unwrap();

    let status = Command::new(env::current_exe().unwrap())
        .env("STILRA_TEST_CURSOR_HOME", "1")
        .env("HOME", &home)
        .env("XCURSOR_PATH", "/missing:~/.icons")
        .env("XCURSOR_THEME", "Fixture")
        .args(["--exact", "xcursor_path_finds_user_themes_below_home"])
        .status()
        .unwrap();
    fs::remove_dir_all(home).unwrap();
    assert!(status.success());
}
