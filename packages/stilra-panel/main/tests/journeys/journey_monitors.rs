//! The panel on two monitors: which ones have it, the pills of each, and where a click or a
//! shortcut acts.

use std::{fs, path::PathBuf};
use stilra_journey::files_b::halves_png;
use stilra_journey::frame::{Pixels, rgb};
use stilra_journey::icon_theme::install_icon_theme;
use stilra_journey::panel::{panel_control, xdg};
use stilra_journey::{Frame, Journey, Meta, Options};

const PANEL_MONITORS: Meta = Meta {
    name: "panel_monitors",
    risk: "the panel misses a new monitor, `panel { outputs }` leaves the desktop without one, \
           both panels mark the same workspace, or a click or Mod+S acts on the other monitor",
    doc: "docs/usage/panel.md#monitors",
    paths: &[
        "packages/stilra-panel/main",
        "packages/stilra-wm/main/src/handlers/desktop",
        "packages/stilra-wm/color-ops/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/shell-model/src",
        "packages/stilra-wm/proto-base/src",
        "packages/stilra-wm/lifecycle/src",
        "packages/stilra-wm/shell-proto/src",
        "packages/stilra-wm/window-ops/src",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

const LATE_ICONS: Meta = Meta {
    name: "panel_monitors_late_icons",
    risk: "a monitor plugged in while dock icons load gets them, and the first monitor's panel \
           keeps the initial letters",
    doc: "docs/usage/panel.md#monitors",
    paths: &[
        "packages/stilra-panel/main/src/render",
        "libs/toolkit/icons",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

/// Side of a dock icon's file: large enough that a monitor arrives while they still load.
const LARGE_ICON: usize = 2048;

const SIZE: (i32, i32) = (900, 700);
/// Panel width in logical pixels.
const RAIL: i32 = 72;

/// Outputs that have a panel, by their column in the canvas.
fn panels(journey: &Journey) -> Vec<i32> {
    let mut columns: Vec<_> = journey
        .layers()
        .iter()
        .filter(|layer| layer.namespace == "panel")
        .filter_map(|layer| Some(layer.rect?[0] / SIZE.0))
        .collect();
    columns.sort_unstable();
    columns
}

/// Fill of the pill of workspace `number` on the monitor in `column`, beside its digit.
fn pill(frame: &Frame, column: i32, number: i32) -> [u8; 3] {
    let (x, y) = (column * SIZE.0 + 22, 12 + (number - 1) * 28 + 12);
    frame.rgb(x as usize, y as usize)
}

fn write(path: &PathBuf, outputs: &str) {
    let text = format!("panel {{\n outputs = {outputs}\n}}\n");
    fs::write(path, text).expect("write the panel config");
}

#[test]
fn panel_monitors() {
    let config = format!("focus-follows-mouse = no\n{}", panel_control());
    let options = Options {
        size: SIZE,
        outputs: 2,
        config,
        ..Options::default()
    };

    stilra_journey::run(&PANEL_MONITORS, options, |journey: &mut Journey| {
        let path = journey.root().join("panel.conf");
        write(&path, "all");
        let path_text = path.to_str().expect("utf-8 path").to_owned();
        journey.launch(
            env!("CARGO_BIN_EXE_stilra-panel"),
            &["--config", &path_text],
        );
        journey.until("a panel on each monitor", |j| panels(j) == [0, 1]);
        let frame = journey.until_frame("each panel to mark its own workspace", |frame| {
            let active = pill(frame, 0, 1);
            active == pill(frame, 1, 2) && active != pill(frame, 0, 2)
        });
        journey.shot_frame("two-panels", &frame);
        assert_eq!(pill(&frame, 0, 2), pill(&frame, 1, 1), "shown elsewhere");
        assert_ne!(pill(&frame, 0, 2), pill(&frame, 0, 3), "not an empty one");

        // The focus stays on the first monitor; the click still acts on the second.
        assert_eq!(journey.monitors(), ["WM-1#1=1", "WM-2#2=2"]);
        let (x, y) = (SIZE.0 + 35, 12 + 2 * 28 + 12);
        journey.pointer_to(x, y);
        journey.frames(2);
        journey.click(x, y);
        journey.until("workspace 3 on the clicked monitor", |j| {
            j.monitors() == ["WM-1#1=1", "WM-2#2=3"]
        });
        journey.key("Super+1");
        journey.key("Super+s");
        let open = |j: &Journey, column: i32| {
            let rects = j.layers().into_iter().filter(|l| l.namespace == "panel");
            rects
                .filter_map(|layer| layer.rect)
                .any(|[x, _, width, _]| x / SIZE.0 == column && width > RAIL)
        };
        journey.until("the status card on the focused monitor", |j| open(j, 0));
        assert!(!open(journey, 1));
        journey.key("Escape");

        write(&path, "WM-2");
        journey.until("only the second monitor to keep it", |j| panels(j) == [1]);
        write(&path, "\"Some Other 42\"");
        journey.until("the primary monitor to stand in", |j| panels(j) == [0]);
        journey.ctl("output primary WM-2").expect("a new primary");
        journey.until("the panel to follow the primary", |j| panels(j) == [1]);
        write(&path, "\"Stilra Virtual WM-1\" WM-2");
        journey.until("both by name", |j| panels(j) == [0, 1]);

        journey.key("Super+3");
        journey.key("Super+s");
        journey.until("the status card on the second monitor", |j| open(j, 1));
        journey.ctl("output off WM-2").expect("unplugged");
        journey.until("the panel to go with its monitor", |j| panels(j) == [0]);
        assert!(
            !open(journey, 0),
            "the card does not move to another monitor"
        );
        journey.key("Super+s");
        journey.until("a new card on the one that is left", |j| open(j, 0));
        journey.key("Escape");
        journey.ctl("output on WM-2").expect("plugged in again");
        journey.until("the panel to return with it", |j| panels(j) == [0, 1]);
    });
}

#[test]
fn panel_monitors_late_icons() {
    let options = Options {
        size: SIZE,
        outputs: 2,
        config: panel_control(),
        ..Options::default()
    };
    let colors = [
        0xe0206a, 0x20e06a, 0x206ae0, 0xe0e020, 0x20e0e0, 0xe020e0, 0xe08020, 0x8020e0,
    ];

    stilra_journey::run(&LATE_ICONS, options, |journey: &mut Journey| {
        install_icon_theme(&[]);
        let icons = xdg("XDG_DATA_HOME").join("icons/Papirus-Dark/24x24/apps");
        let applications = xdg("XDG_DATA_HOME").join("applications");
        fs::create_dir_all(&applications).expect("create the applications directory");
        let dock = colors.map(|color| {
            let name = format!("late-{color:06x}");
            let icon = halves_png(LARGE_ICON, LARGE_ICON, color, color);
            fs::write(icons.join(format!("{name}.png")), icon).expect("an icon");
            let entry =
                format!("[Desktop Entry]\nType=Application\nName=L\nExec=true\nIcon={name}\n");
            fs::write(applications.join(format!("{name}.desktop")), entry).expect("an app");
            name
        });
        let dock = dock.join(" ");
        let path = journey.root().join("panel.conf");
        write(&path, "all\n dock = \"\"");
        let path_text = path.to_str().expect("utf-8 path").to_owned();
        journey.ctl("output off WM-2").expect("unplugged");
        let panel = journey.launch(
            env!("CARGO_BIN_EXE_stilra-panel"),
            &["--config", &path_text],
        );
        journey.until("a panel on the only monitor", |j| panels(j) == [0]);

        let shown = |frame: &Frame, column: i32| {
            let shows = |color: u32| {
                let rail = [column * SIZE.0, 0, RAIL, SIZE.1];
                frame.pixels(rail).any(|(_, _, pixel)| pixel == rgb(color))
            };
            colors.into_iter().filter(|&color| shows(color)).count()
        };
        // The new panel's surface needs an answer from the compositor, which comes while the
        // first icons of the new dock load.
        journey.app(panel).pause();
        write(&path, &format!("all\n dock = {dock}"));
        journey.ctl("output on WM-2").expect("plugged in");
        journey.app(panel).go_on();
        let frame = journey.until_frame("every icon on both panels", |frame| {
            [shown(frame, 0), shown(frame, 1)] == [colors.len(); 2]
        });
        journey.shot_frame("late-icons", &frame);
    });
}

stilra_journey::catalog!(PANEL_MONITORS, LATE_ICONS);
