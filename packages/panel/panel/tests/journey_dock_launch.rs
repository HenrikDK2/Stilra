//! Launching an app from the dock that opens no window: the tile glows at once and
//! settles back when the launch times out.

use stilra_journey::frame::{self, Rect};
use stilra_journey::panel::{click, panel_control, xdg};
use stilra_journey::{BUTTON_LEFT, Clock, Control, Input, Journey, Meta, Options};

const DOCK_LAUNCH: Meta = Meta {
    name: "dock_launch",
    risk: "a dock launch of an app that opens no window gives no feedback on its tile, or the \
           tile keeps its glow once the launch ended",
    doc: "docs/behavior/behavior-panel.md#window-previews-and-launch-feedback",
    paths: &["packages/panel/panel/src/session/desktop"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/dock_launch.py no-window launch (the real foot launch held at \
                its map gate, the icon lift and the running indicator stay tier 2: they need a \
                client that maps on cue)",
};

const TILE: (i32, i32) = (36, 102);
/// The tile's fill, well inside the rounded corners.
const FILL: Rect = [16, 92, 4, 24];

fn hover(journey: &mut Journey) {
    journey.input(Input::PointerTo {
        x: f64::from(TILE.0),
        y: f64::from(TILE.1),
    });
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
        std::fs::write(
            settings.join("config"),
            "panel {\n dock = launch-no-window\n}\n",
        )
        .expect("pin the app in the dock");
        let entries = xdg("XDG_DATA_HOME").join("applications");
        std::fs::create_dir_all(&entries).expect("create the applications directory");
        std::fs::write(
            entries.join("launch-no-window.desktop"),
            "[Desktop Entry]\nType=Application\nName=No window\nExec=true\nIcon=system-run\n",
        )
        .expect("write the desktop entry");

        let panel = journey.launch_env(
            env!("CARGO_BIN_EXE_panel"),
            &[],
            // The ten-second wait for a window runs in one second.
            &[("WM_TEST_TIME_SCALE", "10")],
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
        assert!(
            journey.app(panel).exited().is_none(),
            "the panel keeps running"
        );
    });
}

stilra_journey::catalog!(DOCK_LAUNCH);
