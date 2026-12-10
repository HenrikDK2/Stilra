//! Files list scrolling: one wheel notch glides whole pixels; a notch burst accelerates,
//! stays capped, keeps moving forward, and the surface goes quiet afterwards.

use stilra_journey::{Clock, Control, Input, Journey, Meta, Options, files_a};

const SCROLL_RETAINED: Meta = Meta {
    name: "scroll_retained",
    risk: "one wheel notch does not translate the retained Files rows by exactly 72 whole \
           pixels (repaint, tear or wrong distance)",
    doc: "docs/behavior/behavior-files.md#selection-and-view-geometry",
    paths: &["packages/file-manager/files/src/app", "libs/toolkit/ui"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/files_scroll.py scroll_retained_rows (case files-scroll)",
};

const SCROLL_BURST: Meta = Meta {
    name: "scroll_burst",
    risk: "a wheel burst moves backwards, does not accelerate past plain notches, exceeds \
           the cap, jumps without animating over frames, or keeps drawing after it settled",
    doc: "docs/behavior/behavior-files.md#selection-and-view-geometry",
    paths: &["packages/file-manager/files/src/app", "libs/toolkit/ui"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/files_scroll_feel.py wheel burst at scale 1 (case files-scroll)",
};

const NOTCH: i64 = 72;

fn items(journey: &Journey, folder: &str, prefix: &str, count: usize) -> std::path::PathBuf {
    let names: Vec<String> = (0..count).map(|n| format!("{prefix}-{n:03}.txt")).collect();
    files_a::folder(journey, folder, &names)
}

/// One vsync, waiting for the app's frame when it draws one.
fn tick(journey: &mut Journey, app: usize) {
    let before = files_a::scrolls(&journey.app(app).log()).len();
    let mut calls = 0;
    journey.until("a Files frame", |j| {
        calls += 1;
        files_a::scrolls(&j.app(app).log()).len() > before || calls > 3
    });
}

#[test]
fn scroll_retained() {
    stilra_journey::run(
        &SCROLL_RETAINED,
        Options::default(),
        |journey: &mut Journey| {
            let folder = items(journey, "scroll", "scroll-item", 60);
            files_a::launch(journey, env!("CARGO_BIN_EXE_files"), &folder, "");
            let [x, y, _, _] = journey.window("files").content.expect("laid out");
            let bounds = [x + 240, y + 100, 210, 85];
            let hover = [x + 240, y + 315, 210, 70];
            let initial = journey.until_frame("Files to list its rows", |_| true);

            journey.input(Input::PointerTo {
                x: f64::from(x + 340),
                y: f64::from(y + 340),
            });
            let before = journey.until_frame("the hovered row to highlight", |f| {
                !files_a::same(f, hover, &initial, hover)
            });
            let expected = [bounds[0], bounds[1] + NOTCH as i32, bounds[2], bounds[3]];
            assert!(
                !files_a::same(&before, bounds, &before, expected),
                "expected visible rows before scrolling"
            );

            journey.input(Input::Wheel { notches: -1 });
            journey.until_frame("the rows to translate by one notch", |f| {
                files_a::same(f, bounds, &before, expected)
            });
        },
    );
}

#[test]
fn scroll_burst() {
    stilra_journey::run(
        &SCROLL_BURST,
        Options::default(),
        |journey: &mut Journey| {
            let folder = items(journey, "feel", "feel-item", 400);
            let app = files_a::launch_animated(journey, env!("CARGO_BIN_EXE_files"), &folder, "");
            let [x, y, _, _] = journey.window("files").content.expect("laid out");
            journey.input(Input::PointerTo {
                x: f64::from(x + 340),
                y: f64::from(y + 340),
            });
            journey.until("Files to paint", |j| {
                !files_a::scrolls(&j.app(app).log()).is_empty()
            });
            let start = files_a::scrolls(&journey.app(app).log()).len();

            // Eight notches 40 ms apart (five 120 Hz frames), one vsync at a time so the app
            // answers each frame callback before the clock moves on.
            for _ in 0..8 {
                journey.input(Input::Wheel { notches: -1 });

                for _ in 0..5 {
                    tick(journey, app);
                }
            }

            // Settled: no frame for twelve vsyncs.
            let mut idle = (0, 0);
            journey.until("the burst to settle", |j| {
                let now = files_a::scrolls(&j.app(app).log()).len();
                idle = if now == idle.0 {
                    (now, idle.1 + 1)
                } else {
                    (now, 0)
                };
                idle.1 >= 12
            });

            let all = files_a::scrolls(&journey.app(app).log());
            let burst = &all[start..];
            assert!(
                burst.windows(2).all(|w| w[0] <= w[1]),
                "wheel burst moved backwards: {burst:?}"
            );
            let end = *burst.last().expect("frames");
            assert!(end > 8 * NOTCH, "no acceleration: {end} {burst:?}");
            assert!(end <= 8 * NOTCH * 4, "acceleration beyond the cap: {end}");
            assert!(
                burst.len() >= 10,
                "wheel burst did not animate over frames: {}",
                burst.len()
            );

            journey.frames(120);
            let quiet = files_a::scrolls(&journey.app(app).log()).len();
            assert_eq!(quiet, all.len(), "frames after the animation settled");
        },
    );
}

stilra_journey::catalog!(SCROLL_RETAINED, SCROLL_BURST);
