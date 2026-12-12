//! Performance uses the live history collected while Processes was open.

use std::time::Duration;
use stilra_journey::{
    BUTTON_LEFT, Clock, Control, Frame, Journey, Meta, Options, Pixels, Rect, frame, panel::click,
};

const PERFORMANCE: Meta = Meta {
    name: "task_manager_performance",
    risk: "Performance loses history or pause on a page switch, leaves stale graphs on a \
           resource or range change, or hides the lower CPU charts from keyboard users",
    doc: "docs/behavior/behavior-surfaces.md#task-manager",
    paths: &["packages/task-manager/task-manager"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "",
};

const APP_ID: &str = "stilra-task-manager";

fn ink(frame: &Frame, area: Rect) -> bool {
    frame
        .pixels(area)
        .filter(|(_, _, [r, g, _])| *r > 145 && *g > 115)
        .count()
        > 15
}

fn live(frame: &Frame, area: Rect) -> bool {
    frame
        .pixels(area)
        .any(|(_, _, [r, g, b])| g > 170 && r < 150 && b < 190)
}

fn inspect_cpu(journey: &mut Journey, [x, y, w, h]: Rect) {
    let caption = [x + 272, y + h - 30, 240, 24];
    let status = [x + 12, y + h - 30, 144, 24];
    let live_cpu = journey.until_frame("CPU timeline and live status", |f| {
        ink(f, caption) && live(f, status)
    });
    journey.shot("cpu");

    // The titlebar moves from the Performance tab to Pause.
    journey.key("Tab");
    journey.key("space");
    let paused = journey.until_frame("paused monitoring", |f| {
        !live(f, status) && frame::max_difference(&live_cpu, f, [x + w - 190, y + 16, 80, 24]) > 50
    });
    journey.key("Left");
    let inspected = journey.until_frame("inspect an older CPU sample", |f| {
        frame::max_difference(&paused, f, caption) > 80
    });
    assert!(
        frame::max_difference(&paused, &inspected, [x + 272, y + 216, w - 380, 240]) > 60,
        "an inspection line appears on the timeline"
    );
    journey.shot("inspection");
    journey.key("Escape");
    journey.until_frame("clear inspection without leaving Performance", |f| {
        frame::max_difference(&paused, f, caption) < 5
    });

    let heading = [x + 272, y + 84, 100, 28];
    let load = [x + 272, y + h - 295, 180, 41];
    let top = journey.until_frame("a CPU graph at the top", |f| ink(f, heading));
    journey.key("End");
    let lower = journey.until_frame("load and scheduling graphs at the bottom", |f| {
        ink(f, load) && frame::max_difference(&top, f, load) > 80
    });
    assert!(
        frame::max_difference(&top, &lower, heading) < 5,
        "CPU heading stays pinned"
    );
    journey.shot("cpu-lower");
    journey.key("Home");
    journey.until_frame("return to the aggregate CPU chart", |f| {
        frame::max_difference(&top, f, load) < 5
    });
}

fn resources(journey: &mut Journey, [x, y, w, _]: Rect) {
    let title = [x + 272, y + 84, 100, 28];
    let graph = [x + 272, y + 148, 180, 32];
    let changed = |before: &Frame, f: &Frame| {
        frame::max_difference(before, f, title) > 80 && frame::max_difference(before, f, graph) > 80
    };

    let cpu = journey.frame();
    click(journey, (x + 116, y + 216), BUTTON_LEFT);
    let memory = journey.until_frame("Memory heading and usage graph", |f| changed(&cpu, f));
    journey.key("Tab");
    journey.key("Return");
    let disk = journey.until_frame("keyboard activates Disk", |f| changed(&memory, f));

    // The leftmost time label changes with the selected window.
    let axis = [x + 272, y + 456, 112, 42];
    click(journey, (x + w - 128, y + 98), BUTTON_LEFT);
    let five = journey.until_frame("five minute time axis", |f| {
        frame::max_difference(&disk, f, axis) > 65
    });
    journey.key("Tab");
    journey.key("Return");
    let fifteen = journey.until_frame("fifteen minute time axis", |f| {
        frame::max_difference(&five, f, axis) > 65
    });
    journey.shot("disk");
    click(journey, (x + 116, y + 412), BUTTON_LEFT);
    let network = journey.until_frame("Network graphs", |f| changed(&fifteen, f));
    click(journey, (x + 116, y + 510), BUTTON_LEFT);
    journey.until_frame("GPU graphs even without a device", |f| changed(&network, f));
    journey.shot("gpu");
}

#[test]
fn task_manager_performance() {
    stilra_journey::run(&PERFORMANCE, Options::default(), |journey| {
        journey.launch(env!("CARGO_BIN_EXE_stilra-task-manager"), &[]);
        journey.until("Task Manager to map", |j| {
            j.windows()
                .iter()
                .any(|w| w.app_id.as_deref() == Some(APP_ID) && w.content.is_some())
        });
        let content = journey.window(APP_ID).content.expect("window content");
        let [x, y, w, h] = content;
        let status = [x + w - 144, y + h - 30, 136, 24];
        let table = journey.until_frame("live process table", |f| live(f, status));
        assert!(
            ink(&table, [x + 320, y + 17, 100, 22]),
            "Performance is available from Processes"
        );

        // Give the sampler enough history to inspect a previous reading.
        journey.advance(Duration::from_secs(2));
        journey.until_frame("first CPU percentage", |f| {
            ink(f, [x + 68, y + 112, 52, 34])
        });
        journey.advance(Duration::from_secs(2));
        journey.until_frame("CPU history", |f| ink(f, [x + 176, y + 151, 92, 48]));
        journey.key("Ctrl+Tab");
        inspect_cpu(journey, content);
        resources(journey, content);

        journey.key("Ctrl+f");
        let returned = journey.until_frame("the process table after switching views", |f| {
            ink(f, [x + 24, y + 270, 88, 24])
        });
        assert!(
            !live(&returned, status),
            "switching views keeps monitoring paused"
        );
        click(journey, (x + w - 148, y + 28), BUTTON_LEFT);
        journey.until_frame("resume from Processes", |f| live(f, status));
    });
}

stilra_journey::catalog!(PERFORMANCE);
