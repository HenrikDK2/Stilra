//! Launching an app from the dock that opens no window: the tile glows at once and
//! settles back when the launch times out. Launched again with a window that maps on cue,
//! the tile shows its running indicator until the window closes.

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

stilra_journey::catalog!(DOCK_LAUNCH);
