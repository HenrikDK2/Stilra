//! A pinned app keeps working when its file is renamed, set aside, removed or replaced,
//! and only pinning ever makes it executable.

use std::os::unix::fs::PermissionsExt;

use stilra_journey::frame::{self, Rect};
use stilra_journey::panel::{click, panel_control, xdg};
use stilra_journey::{BUTTON_LEFT, Journey, Meta, Options};

const TILE: (i32, i32) = (36, 102);
/// The tile's fill, well inside the rounded corners.
const FILL: Rect = [16, 92, 4, 24];

/// Registers an archive manager for squashfs: an AppImage is one to MIME.
fn claim_squashfs() {
    let data = xdg("XDG_DATA_HOME");
    for (path, text) in [
        (
            "mime/subclasses",
            "application/vnd.appimage application/vnd.squashfs\n",
        ),
        (
            "applications/archiver.desktop",
            "[Desktop Entry]\nType=Application\nName=Archiver\nExec=false %f\n\
             MimeType=application/vnd.squashfs;\n",
        ),
        (
            "../config/mimeapps.list",
            "[Default Applications]\napplication/vnd.squashfs=archiver.desktop\n",
        ),
    ] {
        let path = match path.strip_prefix("../config/") {
            Some(name) => xdg("XDG_CONFIG_HOME").join(name),
            None => data.join(path),
        };
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("create it");
        std::fs::write(path, text).expect("write the association");
    }
}

/// A document is not pinned, and a file swapped mid-pin gets no permission.
fn refuses_documents_and_swapped_files(apps: &std::path::Path) {
    let notes = apps.join("notes");
    std::fs::write(&notes, "plain text").expect("write a document");
    assert!(stilra_desktop::DroppedApp::prepare(&notes).is_err());
    let swapped = apps.join("Swapped");
    std::fs::write(&swapped, "#!/bin/sh\n").expect("write an app");
    let dropped = stilra_desktop::DroppedApp::prepare(&swapped).expect("prepare the pin");
    std::fs::write(&swapped, "#!/bin/sh\nexit 1\n").expect("swap the content");
    assert!(dropped.install().is_err());
    let mode = std::fs::metadata(&swapped)
        .expect("the swapped file")
        .permissions();
    assert_eq!(mode.mode() & 0o111, 0, "a changed file is left alone");
}

const DOCK_PIN_FILE: Meta = Meta {
    name: "dock_pin_file",
    risk: "a pinned app whose file is removed vanishes or keeps looking usable, its tile gives \
           no reason and no Unpin, it does not recover when the file returns, or a rename in \
           its folder breaks the pin",
    doc: "docs/usage/panel.md#dock",
    paths: &[
        "packages/stilra-panel/main/src/rail",
        "libs/services/desktop/entries/src",
    ],
    replaces: "no earlier check of a pin whose file changes while the panel runs",
    ..Meta::DEFAULT
};

#[test]
fn dock_pin_file() {
    let options = Options {
        config: panel_control(),
        ..Options::default()
    };

    stilra_journey::run(&DOCK_PIN_FILE, options, |journey: &mut Journey| {
        let settings = xdg("XDG_CONFIG_HOME").join("stilra");
        std::fs::create_dir_all(&settings).expect("create the config directory");
        let apps = journey.home().join("Apps");
        std::fs::create_dir_all(&apps).expect("create the app folder");
        let ran = journey.home().join("ran");
        let original = apps.join("Editor.AppImage");
        let renamed = apps.join("Editor");
        let script = format!("#!/bin/sh\necho >'{}'\n", ran.display());
        let write = |path: &std::path::Path| {
            std::fs::write(path, &script).expect("write the app");
            let mode = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(path, mode).expect("make it executable");
        };
        write(&original);
        let key = stilra_desktop::DroppedApp::prepare(&original)
            .expect("prepare the pin")
            .install()
            .expect("install the pin");
        // A pin made before the pinned path was recorded gets it at the first check.
        let made = xdg("XDG_DATA_HOME").join(format!("applications/{key}.desktop"));
        let text = std::fs::read_to_string(&made).expect("read the pin");
        let older: String = text
            .split_inclusive('\n')
            .filter(|line| !line.starts_with("X-Stilra-Pinned="))
            .collect();
        std::fs::write(&made, older).expect("write the older pin");
        std::fs::write(
            settings.join("config"),
            format!("panel {{\n dock = {key}\n}}\n"),
        )
        .expect("pin the app in the dock");

        journey.launch(env!("CARGO_BIN_EXE_stilra-panel"), &[]);
        journey.until("the panel", |j| j.layer("panel").is_some());
        let present = journey.until_frame("the dock tile", |f| f.rgb(30, 102) != f.rgb(3, 102));

        let entry = xdg("XDG_DATA_HOME").join(format!("applications/{key}.desktop"));
        let pinned_to =
            |end: &str| std::fs::read_to_string(&entry).is_ok_and(|text| text.contains(end));

        // An updater sets the old file aside, then writes the new one.
        let aside = apps.join("Editor.AppImage.backup");
        std::fs::rename(&original, &aside).expect("set the app aside");
        journey.until("the pin to follow", |_| pinned_to(".backup\""));
        write(&original);
        journey.until("the pinned path to win", |_| pinned_to("Editor.AppImage\""));

        std::fs::rename(&original, &renamed).expect("rename the app");
        journey.until("the pin to follow the rename", |_| {
            std::fs::read_to_string(&entry).is_ok_and(|text| text.contains("Apps/Editor\""))
        });
        click(journey, TILE, BUTTON_LEFT);
        journey.until("the renamed app to run", |_| ran.exists());
        journey.pointer_to(640.0, 400.0);

        std::fs::remove_file(&renamed).expect("remove the app");
        std::fs::remove_file(&ran).expect("forget the run");
        journey.until_frame("the tile to dim", |f| {
            frame::max_difference(f, &present, FILL) > 8
        });
        journey.shot("missing");
        click(journey, TILE, BUTTON_LEFT);
        journey.until_frame("the menu that says why", |f| {
            f.rgb(150, 102) != present.rgb(150, 102)
        });
        journey.shot("why");
        journey.key("Escape");

        write(&renamed);
        journey.pointer_to(640.0, 400.0);
        journey.until("the pin to recover", |j| {
            click(j, TILE, BUTTON_LEFT);
            ran.exists()
        });
    });
}

const DOCK_PIN_RESTART: Meta = Meta {
    name: "dock_pin_restart",
    risk: "a pinned AppImage renamed while the panel was stopped shows as missing or does not \
           start, also when it was never started and had no executable bit",
    doc: "docs/usage/panel.md#dock",
    paths: &["libs/services/desktop/entries/src"],
    replaces: "no earlier check of a pin whose file changes while the panel is stopped",
    ..Meta::DEFAULT
};

#[test]
fn dock_pin_restart() {
    let options = Options {
        config: panel_control(),
        ..Options::default()
    };

    stilra_journey::run(&DOCK_PIN_RESTART, options, |journey: &mut Journey| {
        let settings = xdg("XDG_CONFIG_HOME").join("stilra");
        std::fs::create_dir_all(&settings).expect("create the config directory");
        let apps = journey.home().join("Apps");
        std::fs::create_dir_all(&apps).expect("create the app folder");
        claim_squashfs();

        // An executable app, and a download nobody has started or made executable.
        for (name, mode) in [("Editor", 0o755), ("Viewer", 0o644)] {
            let ran = journey.home().join(format!("ran-{name}"));
            let original = apps.join(format!("{name}.AppImage"));
            let renamed = apps.join(name);
            let script = format!("#!/bin/sh\necho >'{}'\n", ran.display());
            std::fs::write(&original, script).expect("write the app");
            std::fs::set_permissions(&original, std::fs::Permissions::from_mode(mode))
                .expect("set the mode");
            let mode_of = |path: &std::path::Path| {
                let info = std::fs::metadata(path).expect("the app");
                info.permissions().mode() & 0o777
            };
            let dropped = stilra_desktop::DroppedApp::prepare(&original).expect("prepare the pin");
            assert_eq!(mode_of(&original), mode, "hovering grants nothing");
            let key = dropped.install().expect("install the pin");
            assert_eq!(
                mode_of(&original),
                mode | 0o100,
                "pinning makes it executable"
            );
            std::fs::write(
                settings.join("config"),
                format!("panel {{\n dock = {key}\n}}\n"),
            )
            .expect("pin the app in the dock");

            let pins = stilra_desktop::Applications::installed();
            let mut launch = pins.find(&key).expect("the pin").open().expect("it starts");
            assert_eq!(
                launch.command_mut().get_program(),
                original.as_os_str(),
                "the archive manager does not capture the app"
            );

            // The panel is not running while the file is renamed, and another
            // download then takes the old name.
            std::fs::rename(&original, &renamed).expect("rename the app");
            std::fs::write(&original, "#!/bin/sh\nexit 1\n").expect("download it again");

            let panel = journey.launch(env!("CARGO_BIN_EXE_stilra-panel"), &[]);
            journey.until("the panel", |j| j.layer("panel").is_some());
            journey.until_frame("the dock tile", |f| f.rgb(30, 102) != f.rgb(3, 102));
            click(journey, TILE, BUTTON_LEFT);
            journey.until("the renamed app to run", |_| ran.exists());
            journey.app(panel).kill();
            journey.until("the panel to leave", |j| j.layer("panel").is_none());
            journey.pointer_to(640.0, 400.0);
        }

        // Another file in the folder is not the pinned one, however alike.
        let viewer = apps.join("Viewer");
        let impostor = apps.join("Impostor");
        std::fs::remove_file(&viewer).expect("remove the pinned app");
        std::fs::remove_file(apps.join("Viewer.AppImage")).expect("remove the download");
        std::fs::write(&impostor, "#!/bin/sh\n").expect("write another file");
        let config = std::fs::read_to_string(settings.join("config")).expect("read the dock");
        let key = config.split_whitespace().nth(4).expect("the pinned ID");
        let open = || {
            let pins = stilra_desktop::Applications::installed();
            let pin = pins.find(key).expect("the pin is installed");
            pin.open().err()
        };
        assert_eq!(
            open(),
            Some(stilra_desktop::OpenError::Missing(viewer.clone()))
        );

        // A file put at the pinned path never becomes executable, clicked or not.
        std::fs::rename(&impostor, &viewer).expect("replace the app");
        let panel = journey.launch(env!("CARGO_BIN_EXE_stilra-panel"), &[]);
        journey.until("the panel", |j| j.layer("panel").is_some());
        journey.until_frame("the dock tile", |f| f.rgb(30, 102) != f.rgb(3, 102));
        click(journey, TILE, BUTTON_LEFT);
        journey.until("the refusal", |j| {
            j.app(panel).log().contains("is not executable")
        });
        assert_eq!(
            open(),
            Some(stilra_desktop::OpenError::NotExecutable(viewer.clone()))
        );
        let mode = std::fs::metadata(&viewer)
            .expect("the replacement")
            .permissions();
        assert_eq!(mode.mode() & 0o111, 0, "no launch makes a file executable");

        refuses_documents_and_swapped_files(&apps);
    });
}

stilra_journey::catalog!(DOCK_PIN_FILE, DOCK_PIN_RESTART);
