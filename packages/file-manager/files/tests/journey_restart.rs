//! Files keeps what the user set across a full restart: the sidebar width and the view
//! (mode, zoom, hidden files).

use stilra_journey::{
    BUTTON_LEFT, Clock, Control, Frame, Input, Journey, Meta, Options, Pixels, Rect, files_a, frame,
};

macro_rules! meta {
    ($const:ident, $name:literal, $risk:literal) => {
        const $const: Meta = Meta {
            name: $name,
            risk: $risk,
            doc: "docs/behavior/behavior-files.md#selection-and-view-geometry",
            paths: &["packages/file-manager/files/src/app", "libs/toolkit/ui"],
            clock: Clock::Virtual,
            full_suite_only: false,
            replaces: "scripts/journey/files_details.py resize_sidebar and files_views.py \
                       verify_view_restart (case files-restart)",
        };
    };
}

meta!(
    SIDEBAR,
    "restart_sidebar",
    "a dragged sidebar width is not saved, or a restarted Files opens at the default width"
);
meta!(
    VIEW,
    "restart_view",
    "a restarted Files forgets the chosen view mode, zoom or hidden-files setting"
);
stilra_journey::catalog!(SIDEBAR, VIEW);

const RULE: u32 = 0x715a8b;

fn tree(journey: &Journey, folders: &[&str]) -> std::path::PathBuf {
    let root = journey.home().join("restart");
    std::fs::create_dir(&root).expect("fixture folder");

    for name in folders {
        if name.ends_with(".txt") {
            std::fs::write(root.join(name), vec![0u8; 1100]).expect("fixture file");
        } else {
            std::fs::create_dir(root.join(name)).expect("fixture folder");
        }
    }

    root
}

/// The x of the sidebar's right edge (the divider colour on a list row).
fn edge(frame: &Frame, y: i32) -> Option<i32> {
    frame
        .pixels([200, y, 400, 1])
        .find(|&(_, _, pixel)| pixel == frame::rgb(RULE))
        .map(|(x, _, _)| x)
}

fn close(journey: &mut Journey, app: usize) {
    journey.key("Ctrl+w");
    assert!(journey.until_exit(app), "Files exits cleanly on Ctrl+w");
}

#[test]
fn restart_sidebar() {
    stilra_journey::run(&SIDEBAR, Options::default(), |journey: &mut Journey| {
        let folder = tree(journey, &["A.txt"]);
        let exe = env!("CARGO_BIN_EXE_files");
        let app = files_a::launch(journey, exe, &folder, "");
        let [_, y, _, h] = journey.window("files").content.expect("laid out");
        let row = y + h / 2;
        let frame = journey.until_frame("the sidebar edge to show", |f| edge(f, row).is_some());
        let original = edge(&frame, row).expect("edge");

        journey.input(Input::PointerTo {
            x: f64::from(original),
            y: f64::from(row),
        });
        files_a::until_logged(journey, app, "files-details-cursor EwResize");
        journey.input(Input::Button {
            code: BUTTON_LEFT,
            down: true,
        });
        journey.input(Input::PointerTo {
            x: f64::from(original + 60),
            y: f64::from(row),
        });
        journey.until_frame("the sidebar to resize live", |f| {
            edge(f, row).is_some_and(|x| (x - original - 60).abs() <= 2)
        });
        journey.input(Input::Button {
            code: BUTTON_LEFT,
            down: false,
        });
        journey.input(Input::PointerTo {
            x: 1000.0,
            y: f64::from(row),
        });
        files_a::until_logged(journey, app, "files-details-cursor Default");
        close(journey, app);

        let saved =
            std::fs::read_to_string(journey.home().join("files-journey.conf")).expect("config");
        assert!(
            saved
                .lines()
                .any(|l| l.trim().starts_with("sidebar-width = ")),
            "sidebar width not saved: {saved}"
        );

        files_a::launch(journey, exe, &folder, &saved.replace(files_a::THEME, ""));
        journey.until_frame("the saved sidebar width to apply", |f| {
            edge(f, row).is_some_and(|x| (x - original - 60).abs() <= 2)
        });
    });
}

#[test]
fn restart_view() {
    stilra_journey::run(&VIEW, Options::default(), |journey: &mut Journey| {
        let folder = tree(journey, &["01", "02", "03", ".hidden"]);
        let exe = env!("CARGO_BIN_EXE_files");
        let app = files_a::launch(journey, exe, &folder, "");
        let [x, y, w, h] = journey.window("files").content.expect("laid out");
        let area: Rect = [x + 240, y + 56, w - 240, h - 90];
        files_a::settle(journey);
        let default = journey.until_frame("the default view", |_| true);

        // Grid, one zoom step out and back in, hidden files shown, nothing selected.
        files_a::click(journey, x + 1142, y + 28);
        journey.key("Ctrl+-");
        journey.key("Ctrl+=");
        journey.key("Ctrl+h");
        journey.key("Escape");
        files_a::settle(journey);
        journey.until_frame("the chosen view", |f| {
            !files_a::same(f, area, &default, area)
        });
        files_a::settle(journey);
        let chosen = journey.until_frame("the chosen view to settle", |_| true);
        close(journey, app);

        let saved =
            std::fs::read_to_string(journey.home().join("files-journey.conf")).expect("config");
        assert!(
            saved.contains("hidden = yes"),
            "hidden files not saved: {saved}"
        );
        files_a::launch(journey, exe, &folder, &saved.replace(files_a::THEME, ""));
        journey.until_frame("the restarted Files to show the chosen view", |f| {
            frame::max_difference(&chosen, f, area) <= 2
        });
    });
}
