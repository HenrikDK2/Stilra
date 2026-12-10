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
    start(journey, exe, folder, &format!("animations = off\n{extra}"), "off")
}

/// [`launch`] with the app's own motion on (scroll glide, flywheel).
pub fn launch_animated(journey: &mut Journey, exe: &str, folder: &Path) -> usize {
    start(journey, exe, folder, "", "on")
}

fn start(journey: &mut Journey, exe: &str, folder: &Path, config: &str, motion: &str) -> usize {
    let path = journey.home().join("files-journey.conf");
    std::fs::write(&path, format!("{config}{THEME}")).expect("config");
    let (config, folder) = (path.to_str().expect("utf-8"), folder.to_str().expect("utf-8"));
    let args = ["--config", config, folder];
    let env = [("WM_FILES_TRACE", "1"), ("WM_TEST_ANIMATIONS", motion)];
    let app = journey.launch_env(exe, &args, &env);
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

/// Scroll offsets of the `files-frame` trace lines in an app log (`WM_FILES_TRACE`).
pub fn scrolls(log: &str) -> Vec<i64> {
    log.lines()
        .filter(|line| line.starts_with("files-frame "))
        .filter_map(|line| line.split_whitespace().find_map(|f| f.strip_prefix("scroll=")))
        .filter_map(|value| value.parse().ok())
        .collect()
}

/// Whether `rect` of `a` and `shifted` of `b` hold identical pixels.
pub fn same(a: &Frame, rect: Rect, b: &Frame, shifted: Rect) -> bool {
    a.pixels(rect)
        .map(|(_, _, p)| p)
        .eq(b.pixels(shifted).map(|(_, _, p)| p))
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
