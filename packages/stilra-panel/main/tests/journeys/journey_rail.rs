//! The rail sits flush on the screen edge and reserves its strip for tiled windows,
//! its workspace pills show digits and switch the workspace on a click, and the dock
//! menu opens over the desktop, is opaque, and closes on Escape.

use stilra_journey::frame::{self, Rect};
use stilra_journey::panel::{click, panel_control};
use stilra_journey::{BUTTON_LEFT, Control, Frame, Journey, Meta, Options, Pixels};

const PANEL_RAIL: Meta = Meta {
    name: "panel_rail",
    risk: "the rail is not flush with the screen edge or leaves a gap before tiled windows, a \
           workspace pill shows no digit or does not select its workspace on a click, or \
           the dock menu does not open, lets the backdrop show through or stays after \
           Escape",
    doc: "docs/usage/panel.md#dock",
    paths: &[
        "packages/stilra-panel/main",
        "packages/stilra-wm/main/src/handlers/desktop/panel",
        "packages/stilra-wm/color-ops/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/shell-model/src",
        "packages/stilra-wm/proto-base/src",
        "packages/stilra-wm/lifecycle/src",
        "packages/stilra-wm/shell-proto/src",
        "packages/stilra-wm/window-ops/src/panel.rs",
    ],
    replaces: "python journey panel_cases.py panel_flush, window_after_panel, \
                workspace_labels, dock menu open/Escape and assert_opaque_menu (backdrop \
                swap instead of a striped wallpaper) (panel-dashboard)",
    ..Meta::DEFAULT
};

const RAIL: i32 = 72;
const ACCENT: [u8; 3] = [245, 165, 36];
/// Pill centres of workspaces 1 and 2.
const PILLS: [(i32, i32); 2] = [(35, 24), (35, 52)];
/// The first pinned tile.
const TILE: (i32, i32) = (36, 102);
/// Inside the dock menu body, clear of its rounded corners and edge.
const BODY: Rect = [RAIL + 20, TILE.1, 100, 30];

/// Waits until the frame stops changing for three vsyncs and returns it.
fn still(journey: &mut Journey) -> Frame {
    let mut last: Option<Frame> = None;
    let mut same = 0;
    journey.until("the screen to settle", |j| {
        let frame = j.frame();
        same = match &last {
            Some(before) if before.bgra == frame.bgra => same + 1,
            _ => 0,
        };
        last = Some(frame);
        same >= 3
    });

    last.expect("a frame")
}

/// Whether pill `row` is the filled accent one, with the other not.
fn selected(frame: &Frame, row: usize) -> bool {
    PILLS.iter().enumerate().all(|(index, &(x, y))| {
        let filled = frame.rgb(x as usize - 9, y as usize) == ACCENT;

        filled == (index == row)
    })
}

/// Digit ink inside a pill: dark on the accent fill, light on the dark one.
fn digit_ink(frame: &Frame, row: usize, active: bool) -> usize {
    let (x, y) = PILLS[row];
    let area: Rect = [x - 6, y - 8, 12, 17];

    frame
        .pixels(area)
        .filter(|&(_, _, [r, g, b]): &(i32, i32, [u8; 3])| {
            if active {
                r.max(g).max(b) < 100
            } else {
                r.min(g).min(b) > 120
            }
        })
        .count()
}

#[test]
fn panel_rail() {
    let options = Options {
        // The default layout keeps a 12 px outer gap; the case measures the rail alone.
        config: format!("{}gaps {{\n inner = 0\n outer = 0\n}}\n", panel_control()),
        ..Options::default()
    };

    stilra_journey::run(&PANEL_RAIL, options, |journey: &mut Journey| {
        let panel = journey.launch(env!("CARGO_BIN_EXE_stilra-panel"), &[]);
        let layer = journey.until_frame("the pills", |f| selected(f, 0)).width;
        assert!(layer > 0);

        // Flush on the edge, full height; tiled windows start right after it.
        let rail = journey.layer("panel").expect("the panel layer").rect;
        assert_eq!(
            rail,
            Some([0, 0, RAIL, 800]),
            "the rail is flush and full height"
        );
        let client = journey.add_client();
        journey
            .client(client)
            .create_window("rail-tile", 0x30_70_a0);
        journey.until("the window to tile", |j| j.windows().len() == 1);
        let tile = journey.window("rail-tile").rect.expect("laid out");
        assert_eq!(
            tile[0], RAIL,
            "the tile starts right after the rail, with no gap"
        );
        let content = journey.content("rail-tile");
        assert!(
            content[0] >= RAIL,
            "the window content stays out of the rail"
        );

        // Both pills show their digit.
        let frame = journey.until_frame("digits in both pills", |f| {
            digit_ink(f, 0, true) >= 8 && digit_ink(f, 1, false) >= 8
        });
        assert!(selected(&frame, 0), "workspace 1 is selected at the start");

        // Clicking a pill selects its workspace.
        for (target, row) in [(1usize, 1usize), (0, 0)] {
            click(journey, PILLS[target], BUTTON_LEFT);
            journey.pointer_to(400.0, 400.0);
            journey.until(&format!("workspace {} to be active", target + 1), |j| {
                j.workspace() == target
            });
            let frame = journey.until_frame(&format!("pill {} to be labelled", row + 1), |f| {
                selected(f, row) && (0..2).all(|pill| digit_ink(f, pill, pill == row) >= 8)
            });
            assert!(selected(&frame, row));
        }

        // The dock menu covers the desktop and Escape clears it.
        let closed = journey.frame();
        let menu: Rect = [RAIL + 4, TILE.1 - 12, 150, 70];
        click(journey, TILE, 273);
        let opened = journey.until_frame("the dock menu", |f| {
            frame::max_difference(f, &closed, menu) > 30
        });
        assert!(
            frame::max_difference(&opened, &closed, [RAIL + 300, 300, 200, 200]) <= 2,
            "the menu stays beside the dock"
        );
        let over_window = still(journey);
        journey.key("Escape");
        journey.until_frame("the dock menu to close", |f| {
            frame::max_difference(f, &closed, menu) <= 2
        });

        // Separate panel menus use the popover tint (93% opaque, docs/usage/display.md): with
        // the window floated off it, the body changes only by the faint backdrop.
        journey.key("Super+t");
        journey.until("the window to float off the menu", |j| {
            j.window("rail-tile").floating && j.animation().settled
        });
        let bare = still(journey);
        assert!(
            frame::max_difference(&bare, &closed, BODY) > 30,
            "the backdrop behind the menu changed"
        );
        click(journey, TILE, 273);
        journey.until_frame("the dock menu over the desktop", |f| {
            frame::max_difference(f, &bare, menu) > 30
        });
        let over_desktop = still(journey);
        let through = frame::max_difference(&over_desktop, &over_window, BODY);
        assert!(
            (3..=16).contains(&through),
            "the dock menu takes the popover tint: the backdrop shows through at about 7%, \
             not fully opaque and not clear ({through})"
        );
        journey.key("Escape");
        journey.until_frame("the dock menu to close again", |f| {
            frame::max_difference(f, &bare, menu) <= 2
        });
        assert!(
            journey.app(panel).exited().is_none(),
            "the panel keeps running"
        );
    });
}

stilra_journey::catalog!(PANEL_RAIL);
