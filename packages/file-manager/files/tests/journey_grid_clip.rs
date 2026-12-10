//! Files Grid view: a selected tile's long name sits whole inside its caption pill.

use stilra_journey::{Clock, Control, Frame, Journey, Meta, Options, Pixels, Rect, files_a, frame};

const GRID_CLIP: Meta = Meta {
    name: "grid_clip",
    risk: "a long Grid name wraps past or onto the sides of its selection pill, or the last \
           line reaches the pill bottom, for the first and the last tile",
    doc: "docs/behavior/behavior-files.md#selection-and-view-geometry",
    paths: &["packages/file-manager/files/src/app", "libs/toolkit/ui"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/files_grid_clip.py (case files-grid-clip)",
};

const NAMES: [&str; 2] = [
    "stilra-profile-20261209T181539-c5gh5y.zip",
    "zstilra-profile-20261209T181539-c5gh5y.zip",
];
const INK: u8 = 200;

/// Every glyph row lies inside the pill, away from its sides; the name wraps to 3 lines.
fn check_whole(frame: &Frame, area: Rect, label: &str) {
    let (rows, span) = files_a::pill_box(frame, area);
    let (left, right) = span.unwrap_or_else(|| panic!("{label}: no pill"));
    let ink = |x: i32, y: i32| {
        frame
            .pixels([x, y, 1, 1])
            .any(|(_, _, p)| p.iter().all(|&c| c >= INK))
    };

    let (first, last) = (rows[0], rows[rows.len() - 1]);
    let mut inside = Vec::new();

    for y in first..=last {
        if (left..=right).any(|x| ink(x, y)) {
            inside.push(y);
            let edge: Vec<i32> = (left..left + 3)
                .chain(right - 2..=right)
                .filter(|&x| ink(x, y))
                .collect();
            assert!(
                edge.is_empty(),
                "{label}: glyphs touch the pill sides at row {y}: {edge:?}"
            );
        }
    }

    assert!(!inside.is_empty(), "{label}: no ink in the pill");
    let lines = 1 + inside.windows(2).filter(|w| w[1] - w[0] > 3).count();
    assert!(
        lines >= 3,
        "{label}: name did not wrap to 3 lines ({lines})"
    );
    let gap = last - inside[inside.len() - 1];
    assert!(
        gap >= 2,
        "{label}: last line reaches the pill bottom ({gap})"
    );
}

#[test]
fn grid_clip() {
    stilra_journey::run(&GRID_CLIP, Options::default(), |journey: &mut Journey| {
        let mut names: Vec<String> = NAMES.iter().map(|n| (*n).to_owned()).collect();
        names.extend((0..30).map(|n| format!("t-{n:02}.txt")));
        let folder = files_a::folder(journey, "Zips", &names);
        files_a::launch(journey, env!("CARGO_BIN_EXE_files"), &folder, "");
        let [x, y, w, h] = journey.window("files").content.expect("laid out");
        let area = [x + 240, y + 60, (w - 260).min(600), h - 70];

        journey.key("Ctrl+2");
        journey.key("Ctrl+0");
        journey.key("Escape");
        journey.until_frame("Files to show Grid with nothing selected", |f| {
            f.count(area, frame::rgb(0xffffff), 30) > 200 && files_a::pill_box(f, area).0.is_empty()
        });

        let mut floor = 0;

        for (key, label) in [("Home", "first"), ("End", "last")] {
            journey.key(key);
            let shown = journey.until_frame(&format!("the {label} tile to show its pill"), |f| {
                let rows = files_a::pill_box(f, area).0;
                rows.len() >= 40 && rows[0] > floor
            });
            floor = files_a::pill_box(&shown, area).0[0] + 40;
            check_whole(&shown, area, label);
        }
    });
}

stilra_journey::catalog!(GRID_CLIP);
