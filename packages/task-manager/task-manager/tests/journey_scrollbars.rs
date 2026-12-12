//! Scroll indicators on the process list and resource charts are transient.

use std::time::Duration;
use stilra_journey::{
    BUTTON_LEFT, Clock, Control, Frame, Input, Journey, Meta, Options, Pixels, Rect, frame,
    panel::click,
};

const SCROLLBARS: Meta = Meta {
    name: "task_manager_scrollbars",
    risk: "scrolling gives no position feedback or leaves a scrollbar on idle processes or charts",
    doc: "docs/behavior/behavior-surfaces.md#task-manager",
    paths: &["packages/task-manager/task-manager"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "",
};

const APP_ID: &str = "stilra-task-manager";

fn thumb_pixels(frame: &Frame, track: Rect, threshold: u8) -> usize {
    frame
        .pixels(track)
        .filter(|(_, _, [r, g, b])| *r > threshold && *g > threshold && *b > threshold)
        .count()
}

fn scroll(journey: &mut Journey, track: Rect, view: &str) {
    // The process gutter also contains faint separators and a hovered row.
    // Wait past intermediate fade frames until only that background remains.
    let idle = |f: &Frame| thumb_pixels(f, track, if view == "processes" { 48 } else { 24 }) == 0;
    assert!(idle(&journey.frame()), "idle {view}");
    journey.input(Input::Wheel { notches: -1 });
    journey.until_frame(&format!("{view} scroll indicator"), |f| {
        thumb_pixels(f, track, 80) > 32
    });
    journey.shot(&format!("{view}-scroll"));
    // The final scroll frame starts the hold. Allow for momentum and fade
    // without injecting more input or relying on a new resource sample.
    journey.advance(Duration::from_secs(2));
    journey.until_frame(&format!("{view} indicator fades"), idle);
    journey.shot(&format!("{view}-idle"));
}

#[test]
fn task_manager_scrollbars() {
    stilra_journey::run(&SCROLLBARS, Options::default(), |journey| {
        // Even a minimal PID namespace needs enough rows to overflow the list.
        for _ in 0..12 {
            journey.launch_piped("cat", &[], &[]);
        }
        journey.launch_env(
            env!("CARGO_BIN_EXE_stilra-task-manager"),
            &[],
            &[("WM_TEST_ANIMATIONS", "on"), ("STILRA_MOTION_SPEED", "1")],
        );
        journey.until("Task Manager to map", |j| {
            j.windows()
                .iter()
                .any(|w| w.app_id.as_deref() == Some(APP_ID) && w.content.is_some())
        });
        let [x, y, w, h] = journey.window(APP_ID).content.expect("window content");
        let status = [x + w - 144, y + h - 30, 136, 24];
        let live = |f: &Frame| {
            f.pixels(status)
                .any(|(_, _, [r, g, b])| g > 170 && r < 150 && b < 190)
        };
        journey.until_frame("live process table", live);
        // The extra cat workers populate the flat list.
        click(journey, (x + 70, y + 232), BUTTON_LEFT);
        click(journey, (x + w - 160, y + 26), BUTTON_LEFT);
        let table = journey.until_frame("pause sampling", |f| !live(f));
        journey.input(Input::PointerTo {
            x: f64::from(x + 200),
            y: f64::from(y + 320),
        });
        scroll(journey, [x + w - 8, y + 304, 4, h - 344], "processes");
        journey.key("Ctrl+Tab");
        journey.until_frame("CPU chart", |f| {
            frame::max_difference(&table, f, [x + 24, y + 270, 88, 24]) > 80
        });
        scroll(journey, [x + w - 18, y + 268, 4, h - 308], "performance");
    });
}

stilra_journey::catalog!(SCROLLBARS);
