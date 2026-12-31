//! Launching an app from the dock that opens no window: the tile glows at once and
//! settles back when the launch times out. Launched again with a window that maps on cue,
//! the tile shows its running indicator until the window closes.

use std::os::unix::fs::PermissionsExt;

use stilra_journey::frame::{self, Rect};
use stilra_journey::panel::{click, panel_control, xdg};
use stilra_journey::{BUTTON_LEFT, Control, Journey, Meta, Options};

const DOCK_LAUNCH: Meta = Meta {
    name: "dock_launch",
    risk: "a dock launch of an app that opens no window gives no feedback on its tile, or the \
           tile keeps its glow once the launch ended, or the running indicator does not \
           appear beside the tile of the mapped app or stays after its window closed",
    doc: "docs/usage/panel.md#window-previews",
    paths: &[
        "packages/stilra-panel/main/src/session/desktop",
        "packages/stilra-panel/main/src/rail",
    ],
    replaces: "python journey dock_launch.py no-window launch and the running indicator \
                (foot replaced by an in-process test client that maps on cue; the real foot \
                launch held at its map gate and the icon lift stay tier 2)",
    ..Meta::DEFAULT
};

const TILE: (i32, i32) = (36, 102);
/// The tile's fill, well inside the rounded corners.
const FILL: Rect = [16, 92, 4, 24];
/// The rail edge beside the tile, where its running indicator sits.
const EDGE: Rect = [0, 82, 8, 40];

fn hover(journey: &mut Journey) {
    journey.pointer_to(TILE.0, TILE.1);
}

#[test]
fn dock_launch() {
    let options = Options {
        config: panel_control(),
        ..Options::default()
    };

    stilra_journey::run(&DOCK_LAUNCH, options, |journey: &mut Journey| {
        let settings = xdg("XDG_CONFIG_HOME").join("stilra");
        std::fs::create_dir_all(&settings).expect("create the config directory");
        let local = journey.home().join("org.example.NoWindow.desktop");
        std::fs::write(
            &local,
            "[Desktop Entry]\nType=Application\nName=No window\nExec=true\nIcon=system-run\n",
        )
        .expect("write the desktop entry");
        let key = stilra_desktop::DroppedApp::prepare(&local)
            .expect("prepare a local launcher")
            .install()
            .expect("install the pin under its generated ID");
        std::fs::write(
            settings.join("config"),
            format!("panel {{\n dock = {key}\n}}\n"),
        )
        .expect("pin the app in the dock");

        let panel = journey.launch_env(
            env!("CARGO_BIN_EXE_stilra-panel"),
            &[],
            // The ten-second wait for a window runs in one second.
            &[("WM_TEST_TIME_SCALE", "10"), ("WM_TEST_ANIMATIONS", "on")],
        );
        journey.until("the panel", |j| j.layer("panel").is_some());
        let idle = journey.until_frame("the dock tile", |f| f.rgb(30, 102) != f.rgb(3, 102));
        hover(journey);
        let resting = journey.until_frame("the hovered tile", |f| {
            frame::max_difference(f, &idle, FILL) > 4
        });

        click(journey, TILE, BUTTON_LEFT);
        let pulsing = journey.until_frame("the launch pulse", |f| {
            frame::max_difference(f, &resting, FILL) > 8
        });
        // The launch action runs on release, but activation requires the press serial.
        // Leave the pointer still and require another distinct pulse frame.
        journey.until_frame("the stationary launch pulse to advance", |f| {
            frame::max_difference(f, &resting, FILL) > 8
                && frame::max_difference(f, &pulsing, FILL) > 5
        });
        journey.shot("pulse");
        assert!(frame::max_difference(&pulsing, &idle, FILL) > 8);

        // No window ever maps: the glow fades and the tile stays
        // settled for 30 frames.
        let (mut seen, mut last) = (0u32, 0u32);
        journey.until_frame("the tile to settle after the timeout", |f| {
            seen += 1;

            if frame::max_difference(f, &resting, FILL) > 8 {
                last = seen;
            }

            seen > last + 30
        });

        // Launched again, the app maps a window on cue: the running indicator appears at
        // the rail edge beside its tile and clears once the window closes.
        click(journey, TILE, BUTTON_LEFT);
        journey.until_frame("the second launch pulse", |f| {
            frame::max_difference(f, &resting, FILL) > 8
        });
        journey.pointer_to(640.0, 400.0);
        let client = journey.add_client();
        journey
            .client(client)
            .create_window("org.example.NoWindow", 0x30_70_a0);
        journey.until("the launched window to map", |j| j.windows().len() == 1);
        journey.until_frame("the running indicator", |f| {
            frame::max_difference(f, &idle, EDGE) > 25
        });
        journey.key("Super+d");
        journey.until("the window to close", |j| j.windows().is_empty());
        journey.until_frame("the running indicator to clear", |f| {
            frame::max_difference(f, &idle, EDGE) <= 2
        });
        assert!(
            journey.app(panel).exited().is_none(),
            "the panel keeps running"
        );
    });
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
        std::fs::write(
            settings.join("config"),
            format!("panel {{\n dock = {key}\n}}\n"),
        )
        .expect("pin the app in the dock");

        journey.launch(env!("CARGO_BIN_EXE_stilra-panel"), &[]);
        journey.until("the panel", |j| j.layer("panel").is_some());
        let present = journey.until_frame("the dock tile", |f| f.rgb(30, 102) != f.rgb(3, 102));

        std::fs::rename(&original, &renamed).expect("rename the app");
        let entry = xdg("XDG_DATA_HOME").join(format!("applications/{key}.desktop"));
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

            // The panel is not running while the file is renamed.
            std::fs::rename(&original, &renamed).expect("rename the app");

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

        // A document is not pinned, and a file swapped mid-pin gets nothing.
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
    });
}

stilra_journey::catalog!(DOCK_LAUNCH, DOCK_PIN_FILE, DOCK_PIN_RESTART);
