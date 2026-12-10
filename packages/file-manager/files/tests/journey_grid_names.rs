//! Files Grid view: the focused tile overlays its whole name on the selection pill.

use stilra_journey::{Clock, Control, Frame, Journey, Meta, Options, Pixels, Rect, frame};

const GRID_NAMES: Meta = Meta {
    name: "grid_names",
    risk: "the focused Grid tile keeps its name truncated, loses the pill behind the wrapped \
           lines, grows without bound, or draws a selection highlight with no rename",
    doc: "docs/behavior/behavior-files.md#selection-and-view-geometry",
    paths: &["packages/file-manager/files/src/app", "libs/toolkit/ui"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/files_grid_names.py grid_names up to the rename (case \
               files-trash, step 'show a long grid name in full when selected')",
};

/// Theme colours of the fixture config (files_fixture.py `fixture_theme`).
const THEME: &str = "theme {\n popover = #493366\n accent = #1266aa\n accent-soft = #2b527d\n \
                     separator = #715a8b\n card = #315677\n focus = #19e7f2\n}\n";
/// The caption pill (`accent-soft`): no other element of the fixture folder draws it.
const PILL: u32 = 0x2b527d;
/// The accent: a selection highlight, never part of the quiet caption pill.
const ACCENT: u32 = 0x1266aa;
/// A highlight is a long run of the accent; glyph strokes stay far shorter.
const RUN: usize = 24;
/// Caption line height at scale 1.
const LINE: usize = 17;
const LONG: &str = "Bloodborne-Linux-x86_64.AppImage";

/// Rows of `area` holding the caption pill.
fn pill_rows(frame: &Frame, area: Rect) -> Vec<i32> {
    frame.rows_with_run(area, frame::rgb(PILL), 0, 4)
}

/// Unselected-name white and dark on-accent ink inside the pill rows.
fn tally(frame: &Frame, area: Rect, rows: &[i32]) -> (usize, usize) {
    let [x, _, w, _] = area;
    let (mut white, mut dark) = (0, 0);

    for &y in rows {
        for (_, _, pixel) in frame.pixels([x, y, w, 1]) {
            white += usize::from(pixel.iter().all(|&c| c >= 225));
            dark += usize::from(pixel.iter().all(|&c| c <= 50));
        }
    }

    (white, dark)
}

#[test]
fn grid_names() {
    stilra_journey::run(&GRID_NAMES, Options::default(), |journey: &mut Journey| {
        let home = journey.home();
        let folder = home.join(".grid-names");
        std::fs::create_dir(&folder).expect("fixture folder");
        std::fs::write(folder.join(LONG), b"x").expect("fixture file");

        for number in 0..12 {
            std::fs::write(folder.join(format!("file-{number:02}.txt")), b"x")
                .expect("fixture file");
        }

        let config = home.join("files-journey.conf");
        std::fs::write(&config, format!("animations = off\n{THEME}")).expect("config");
        let config = config.to_str().expect("utf-8 path");
        let folder = folder.to_str().expect("utf-8 path");
        let files = env!("CARGO_BIN_EXE_files");
        journey.launch(files, &["--config", config, folder]);
        journey.until("Files to map its window", |journey| {
            journey
                .windows()
                .iter()
                .any(|w| w.app_id.as_deref() == Some("files"))
        });
        // The first tile row and the row below it (files_grid_names.py `area`), past the
        // header and sidebar, which use the pill colour for their own selection.
        let [x, y, _, _] = journey.window("files").content.expect("laid out");
        let area = [x + 240, y + 60, 560, 330];

        journey.key("Ctrl+2");
        journey.key("Ctrl+0");
        journey.key("Escape");
        journey.until_frame("Files to show Grid with nothing selected", |frame| {
            frame.count(area, frame::rgb(0xffffff), 30) > 200 && pill_rows(frame, area).is_empty()
        });

        journey.key("Home");
        let selected = journey.until_frame("the focused tile to show its whole name", |frame| {
            pill_rows(frame, area).len() * 10 >= 26 * LINE
        });
        let rows = pill_rows(&selected, area);
        let height = (rows[rows.len() - 1] - rows[0] + 1) as usize;
        assert!(
            height <= 8 * LINE,
            "caption pill is unbounded: {height} rows"
        );
        let (white, dark) = tally(&selected, area, &rows);
        assert!(
            white > 40 && dark == 0,
            "expanded name is not white: {white} {dark}"
        );
        let highlight = selected.rows_with_run(area, frame::rgb(ACCENT), 0, RUN);
        assert!(
            highlight.is_empty(),
            "highlight without a selection: rows {highlight:?}"
        );
    });
}

stilra_journey::catalog!(GRID_NAMES);
