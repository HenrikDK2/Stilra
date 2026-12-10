//! Shared by the Files journey cases: launch the app on a private folder with the
//! fixture theme and read its caption pill from frames.

use crate::{Control, Frame, Journey, Pixels, Rect, frame};
use std::path::{Path, PathBuf};

/// Theme colours of the Python fixture config (files_fixture.py `fixture_theme`).
pub const THEME: &str = "theme {\n popover = #493366\n accent = #1266aa\n accent-soft = #2b527d\n \
                         separator = #715a8b\n card = #315677\n focus = #19e7f2\n}\n";
/// The caption pill (`accent-soft`).
pub const PILL: u32 = 0x2b527d;

/// Starts Files (`exe`) on `folder` with `extra` config text plus the fixture theme, and
/// waits for its window. Returns the app index.
pub fn launch(journey: &mut Journey, exe: &str, folder: &Path, extra: &str) -> usize {
    let config = journey.home().join("files-journey.conf");
    std::fs::write(&config, format!("animations = off\n{extra}{THEME}")).expect("config");
    let (config, folder) = (config.to_str().expect("utf-8"), folder.to_str().expect("utf-8"));
    let app = journey.launch(exe, &["--config", config, folder]);
    journey.until("Files to map its window", |journey| {
        journey
            .windows()
            .iter()
            .any(|w| w.app_id.as_deref() == Some("files"))
    });

    app
}

/// Creates `names` as one-byte files in a new folder `name` under HOME.
pub fn folder(journey: &Journey, name: &str, names: &[String]) -> PathBuf {
    let folder = journey.home().join(name);
    std::fs::create_dir(&folder).expect("fixture folder");

    for file in names {
        std::fs::write(folder.join(file), b"x").expect("fixture file");
    }

    folder
}

/// Rows of `area` holding the caption pill, and the pill's column span on them.
pub fn pill_box(frame: &Frame, area: Rect) -> (Vec<i32>, Option<(i32, i32)>) {
    let rows = frame.rows_with_run(area, frame::rgb(PILL), 0, 4);
    let mut span: Option<(i32, i32)> = None;

    for (x, y, pixel) in frame.pixels(area) {
        if pixel == frame::rgb(PILL) && rows.contains(&y) {
            span = Some(span.map_or((x, x), |(a, b)| (a.min(x), b.max(x))));
        }
    }

    (rows, span)
}
