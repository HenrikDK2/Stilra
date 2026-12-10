//! Dragging a pinned dock tile into the empty rail below the last pin moves it to the
//! end of the pin list and the panel saves the new order.

use stilra_journey::frame::{self, Rect};
use stilra_journey::panel::{panel_control, xdg};
use stilra_journey::{BUTTON_LEFT, Clock, Control, Input, Journey, Meta, Options};

const DOCK_DRAG: Meta = Meta {
    name: "dock_drag",
    risk: "a drag of a pinned tile starts no gap, the drop in blank rail space does not move \
           the pin to the end, the saved pin list changes other pins, or the panel keeps \
           the dragged tile where it was",
    doc: "docs/behavior/behavior-panel.md#configuration-and-dock",
    paths: &["packages/panel/panel"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/dock_drag.py 'reorder a pinned app by dropping into blank rail \
                space' (drags of Files and browser offers need a data-source client, tier 2)",
};

const TILES: [(i32, i32); 3] = [(36, 102), (36, 150), (36, 198)];
const BLANK: (i32, i32) = (57, 250);
const RAIL_TILES: Rect = [0, 90, 72, 150];

fn pointer(journey: &mut Journey, (x, y): (i32, i32)) {
    journey.input(Input::PointerTo {
        x: f64::from(x),
        y: f64::from(y),
    });
}

/// The pinned ids the panel last saved, from the `dock =` line.
fn saved(config: &std::path::Path) -> Vec<String> {
    let text = std::fs::read_to_string(config).unwrap_or_default();

    text.lines()
        .find_map(|line| line.trim().strip_prefix("dock"))
        .and_then(|rest| rest.trim_start().strip_prefix('='))
        .map(|ids| ids.split_whitespace().map(str::to_owned).collect())
        .unwrap_or_default()
}

#[test]
fn dock_drag() {
    let options = Options {
        config: panel_control(),
        ..Options::default()
    };

    stilra_journey::run(&DOCK_DRAG, options, |journey: &mut Journey| {
        let entries = xdg("XDG_DATA_HOME").join("applications");
        std::fs::create_dir_all(&entries).expect("create the applications directory");

        for name in ["dd-a", "dd-b", "dd-c"] {
            std::fs::write(
                entries.join(format!("{name}.desktop")),
                format!(
                    "[Desktop Entry]\nType=Application\nName={name}\nExec=true\nIcon=system-run\n"
                ),
            )
            .expect("write a desktop entry");
        }

        let settings = xdg("XDG_CONFIG_HOME").join("stilra");
        std::fs::create_dir_all(&settings).expect("create the config directory");
        let config = settings.join("config");
        std::fs::write(&config, "panel {\n dock = dd-a dd-b dd-c\n}\n").expect("pin three apps");

        let panel = journey.launch(env!("CARGO_BIN_EXE_panel"), &[]);
        journey.until("the panel", |j| j.layer("panel").is_some());
        let rest = journey.until_frame("three dock tiles", |f| {
            TILES
                .iter()
                .all(|&(x, y)| f.rgb(x as usize - 14, y as usize) != f.rgb(3, y as usize))
        });

        // Press the first tile and pull it out: it follows the pointer into the blank rail.
        pointer(journey, TILES[0]);
        journey.frames(2);
        journey.input(Input::Button {
            code: BUTTON_LEFT,
            down: true,
        });
        pointer(journey, (TILES[0].0 + 8, TILES[0].1 + 20));
        journey.frames(6);
        pointer(journey, (TILES[0].0, TILES[0].1 + 60));
        journey.frames(6);
        pointer(journey, BLANK);
        // The panel starts the drag when it handles the motion, after the pointer has
        // moved on: nudge until the drag target shows its gap.
        let mut nudge = 0;
        journey.until("the drag target to open a gap", |j| {
            nudge = 1 - nudge;
            pointer(j, (BLANK.0, BLANK.1 + nudge));
            frame::max_difference(&j.frame(), &rest, RAIL_TILES) > 30
        });
        journey.shot("dragging");
        assert_eq!(
            saved(&config),
            ["dd-a", "dd-b", "dd-c"],
            "nothing is saved before the drop"
        );

        journey.input(Input::Button {
            code: BUTTON_LEFT,
            down: false,
        });
        journey.until("the new order to be saved", |_| {
            saved(&config) == ["dd-b", "dd-c", "dd-a"]
        });
        assert!(
            journey.app(panel).exited().is_none(),
            "the panel keeps running"
        );
    });
}

stilra_journey::catalog!(DOCK_DRAG);
