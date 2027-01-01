//! Pinned apps start the way the same file starts elsewhere, and a missing one stays visible.

use std::{
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};

use stilra_desktop::{AppGroups, Applications, DroppedApp, Launch, OpenError, PinFiles};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("launch-paths-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn file(path: &Path, bytes: &[u8], mode: u32) {
    fs::write(path, bytes).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// A dock whose only installed entry is a pin that runs `target`.
fn dock(dir: &Path, target: &Path) -> AppGroups {
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=Editor\nExec=\"{}\"\n",
        target.display()
    );
    fs::write(dir.join("stilra-pin-0000000000000001.desktop"), text).unwrap();
    AppGroups::with_applications(Applications::scan(&[dir.to_owned()]))
}

fn mode_of(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn starting_a_pin_never_makes_its_file_executable() {
    let dir = scratch("mode");
    let target = dir.join("Editor.AppImage");
    file(&target, b"#!/bin/sh\nexit 0\n", 0o644);

    let opened = dock(&dir, &target)
        .entry("stilra-pin-0000000000000001")
        .expect("the pin resolves")
        .open();

    assert_eq!(opened.err(), Some(OpenError::NotExecutable(target.clone())));
    assert_eq!(mode_of(&target), 0o644);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_execute_bit_removed_before_launch_is_not_restored() {
    let dir = scratch("removed");
    let target = dir.join("Editor.AppImage");
    file(&target, b"#!/bin/sh\nexit 0\n", 0o755);
    let mut launches = [Launch::program(&target), Launch::file(&target)];
    fs::set_permissions(&target, fs::Permissions::from_mode(0o644)).unwrap();

    for launch in &mut launches {
        assert!(launch.spawn().is_err());
        assert_eq!(mode_of(&target), 0o644);
    }

    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_link_named_appimage_starts_and_its_target_keeps_its_mode() {
    let dir = scratch("link");
    let real = dir.join("editor-1.2");
    file(&real, b"#!/bin/sh\nexit 0\n", 0o755);
    let link = dir.join("Editor.AppImage");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=Editor\nExec=\"{}\"\n",
        link.display()
    );
    fs::write(dir.join("org.example.Editor.desktop"), &text).unwrap();
    fs::write(dir.join("stilra-pin-0000000000000001.desktop"), &text).unwrap();
    let applications = Applications::scan(std::slice::from_ref(&dir));

    for id in ["org.example.Editor", "stilra-pin-0000000000000001"] {
        let mut launch = applications.find(id).unwrap().open().unwrap();
        launch.spawn().expect("the linked app starts");
    }

    // An installed entry gets no permission either.
    fs::set_permissions(&real, fs::Permissions::from_mode(0o644)).unwrap();
    let mut launch = applications
        .find("org.example.Editor")
        .unwrap()
        .open()
        .unwrap();
    assert!(launch.spawn().is_err());
    assert_eq!(mode_of(&real), 0o644);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_bookmark_missing_at_startup_keeps_its_tile() {
    let dir = scratch("gone");
    let mut apps = AppGroups::with_applications(Applications::scan(std::slice::from_ref(&dir)));

    let tiles = apps.plan(&["stilra-pin-00000000000000ff"], &[]);

    assert_eq!(tiles.len(), 1, "the pin must not vanish");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_executable_appimage_without_the_extension_can_be_pinned_from_its_window() {
    let dir = scratch("magic");
    let target = dir.join("Editor");
    file(&target, b"\x7fELF\x02\x01\x01\x00AI\x02\0\0\0\0\0", 0o755);

    DroppedApp::prepare_app_image(&target, "org.example.Editor").expect("recognised by content");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_pin_whose_file_is_gone_says_so_and_recovers() {
    let dir = scratch("return");
    let target = dir.join("Editor.AppImage");
    let key = "stilra-pin-0000000000000001";
    let mut apps = dock(&dir, &target);
    let mut files = PinFiles::default();

    assert_eq!(
        apps.entry(key).unwrap().open().err(),
        Some(OpenError::Missing(target.clone()))
    );
    let check = files.check(&apps.pin_targets(&[key]));
    assert_eq!(check.watch, std::slice::from_ref(&dir));
    assert!(apps.set_missing(check.missing));
    let tile = apps.plan(&[key], &[]).remove(0);
    assert!(!tile.installed && tile.missing.unwrap().contains("Editor.AppImage"));

    file(&target, b"#!/bin/sh\n", 0o755);
    let back = files.check(&apps.pin_targets(&[key])).missing;
    assert!(apps.set_missing(back));
    assert!(apps.plan(&[key], &[]).remove(0).installed);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_ordinary_document_without_an_extension_is_never_started() {
    let dir = scratch("document");
    let plain = dir.join("notes");
    file(&plain, b"\x7fELF\x02\x01\x01\x00AI\x02\0\0\0\0\0", 0o644);
    // Never started without the permission, and the refusal says so.
    assert_eq!(
        Launch::open_document(&plain).err(),
        Some(OpenError::NotAllowed(plain.clone()))
    );
    fs::set_permissions(&plain, fs::Permissions::from_mode(0o755)).unwrap();
    let mut launch = Launch::open_document(&plain).unwrap();
    assert_eq!(launch.command_mut().get_program(), plain.as_os_str());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_renamed_appimage_keeps_one_tile_with_its_running_window() {
    let dir = scratch("window");
    let target = dir.join("Editor");
    file(&target, b"\x7fELF\x02\x01\x01\x00AI\x02\0\0\0\0\0", 0o755);
    let key = "stilra-pin-0000000000000001";
    let mut apps = dock(&dir, &target);

    // The window's process is recognised by content, and so is the pin's file.
    assert!((stilra_desktop::icon_lookup().is_app_image)(&target));
    let found = PinFiles::default().check(&apps.pin_targets(&[key]));
    apps.set_app_images(found.app_images);
    assert_eq!(apps.app_image(key), Some(target.as_path()));

    let tiles = apps.plan_with_images(&[key], &["org.example.Editor"], |_| Some(&target));
    assert_eq!(tiles.len(), 1, "the window belongs to the pin");
    fs::remove_dir_all(dir).unwrap();
}

/// The pin's entry lives in the data directory, so the body runs in a child with its own.
#[test]
fn an_update_seen_with_old_targets_keeps_the_record_and_the_next_rename() {
    const NAME: &str = "an_update_seen_with_old_targets_keeps_the_record_and_the_next_rename";
    let Some(data) = std::env::var_os("XDG_DATA_HOME")
        .filter(|_| std::env::var_os("STILRA_PIN_CHILD").is_some())
    else {
        let dir = scratch("update");
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", NAME, "--nocapture"])
            .env("XDG_DATA_HOME", &dir)
            .env("STILRA_PIN_CHILD", "1")
            .status()
            .unwrap();
        assert!(child.success());
        fs::remove_dir_all(dir).unwrap();
        return;
    };

    let data = PathBuf::from(data);
    let [original, aside, renamed] =
        ["Editor.AppImage", "Editor.AppImage.backup", "Editor"].map(|name| data.join(name));
    file(&original, b"#!/bin/sh\n", 0o755);
    let key = DroppedApp::prepare(&original).unwrap().install().unwrap();
    let entry = data.join(format!("applications/{key}.desktop"));
    let runs = |path: &Path| {
        let text = fs::read_to_string(&entry).unwrap();
        let record = format!("X-Stilra-File={}:", fs::metadata(path).unwrap().ino());
        text.contains(&format!("Exec=\"{}\"", path.display())) && text.contains(&record)
    };
    let old = [(key.clone(), original.clone())];
    let new = [(key.clone(), aside.clone())];
    let mut files = PinFiles::default();

    files.check(&old);
    fs::rename(&original, &aside).unwrap();
    files.check(&old);
    assert!(runs(&aside));
    file(&original, b"#!/bin/sh\nexit 0\n", 0o755);
    // The targets still name the old path: the apps were not read again yet.
    files.check(&old);
    // A click follows the update and remembers nothing afterwards: its one write is all.
    let clicked = Applications::installed().find(&key).unwrap().open();
    assert!(clicked.is_ok());
    assert!(runs(&original), "one write moves the path and the record");
    files.check(&new);
    files.check(&old);
    fs::rename(&original, &renamed).unwrap();
    files.check(&old);
    assert!(
        runs(&renamed),
        "the new version is followed, not the backup"
    );
}
