//! A user out of inotify instances loses the pin watch, never the panel.

use stilra_journey::panel::{click, panel_control, xdg};
use stilra_journey::{BUTTON_LEFT, Journey, Meta, Options};

const TILE: (i32, i32) = (36, 102);
/// A user namespace with the instances the panel's other watches take, so none is left for
/// the pins: one more watch, or a pin watch made before them, shows here.
const LIMIT: &str = "echo 6 > /proc/sys/user/max_inotify_instances";

const DOCK_UNWATCHED: Meta = Meta {
    name: "dock_unwatched",
    risk: "at the inotify limit the panel does not start because pinned files cannot be watched",
    doc: "docs/usage/panel.md#dock",
    paths: &[
        "packages/stilra-panel/rail-tray/src",
        "libs/services/desktop/entries/src",
    ],
    replaces: "no earlier check of the panel without inotify",
    ..Meta::DEFAULT
};

#[test]
fn dock_unwatched() {
    let options = Options {
        config: panel_control(),
        ..Options::default()
    };

    stilra_journey::run(&DOCK_UNWATCHED, options, |journey: &mut Journey| {
        let namespace = std::process::Command::new("unshare")
            .args(["--map-current-user", "sh", "-c", LIMIT])
            .status();

        if !namespace.is_ok_and(|status| status.success()) {
            eprintln!("SKIP: no unprivileged user namespaces to set the limit in");
            return;
        }

        let settings = xdg("XDG_CONFIG_HOME").join("stilra");
        std::fs::create_dir_all(&settings).expect("create the config directory");
        let ran = journey.home().join("ran");
        let app = journey.home().join("Editor.AppImage");
        std::fs::write(&app, format!("#!/bin/sh\necho >'{}'\n", ran.display()))
            .expect("write the app");
        let key = stilra_desktop::DroppedApp::prepare(&app)
            .expect("prepare the pin")
            .install()
            .expect("install the pin");
        std::fs::write(
            settings.join("config"),
            format!("panel {{\n dock = {key}\n}}\n"),
        )
        .expect("pin the app in the dock");

        // Without a bus path nothing watches for the bus from a thread, so the count is fixed.
        let limited = format!("export DBUS_SYSTEM_BUS_ADDRESS=tcp:; {LIMIT} && exec \"$0\"");
        let panel = journey.launch(
            "unshare",
            &[
                "--map-current-user",
                "sh",
                "-c",
                &limited,
                env!("CARGO_BIN_EXE_stilra-panel"),
            ],
        );
        journey.until("the panel", |j| j.layer("panel").is_some());
        journey.until_frame("the dock tile", |f| f.rgb(30, 102) != f.rgb(3, 102));
        journey.until("the warning", |j| {
            j.app(panel).log().contains("Pinned files are not watched")
        });
        click(journey, TILE, BUTTON_LEFT);
        journey.until("the pinned app to run", |_| ran.exists());
    });
}

stilra_journey::catalog!(DOCK_UNWATCHED);
