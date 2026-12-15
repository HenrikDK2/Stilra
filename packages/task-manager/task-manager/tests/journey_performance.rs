//! Performance uses the live history collected while Processes was open.

use stilra_journey::{
    BUTTON_LEFT, Clock, Control, Frame, Journey, Meta, Options, Pixels, Rect, frame, panel::click,
};

const PERFORMANCE: Meta = Meta {
    name: "task_manager_performance",
    risk: "Performance loses history or pause on a page switch, leaves stale graphs on a \
           resource or range change, or hides the lower CPU charts from keyboard users",
    doc: "docs/usage/apps.md#task-manager",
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
    let caption = [x + 24, y + h - 30, 240, 24];
    let status = [x + w - 144, y + h - 30, 136, 24];
    let heading = [x + 152, y + 215, 100, 34];
    let history_age = [x + 24, y + 544, 120, 24];
    // The left age label appears only after a nonzero history span. A card's
    // single-reading guide cannot acknowledge the next sampler reply.
    let live_cpu = journey.until_frame("CPU history and live status", |f| {
        ink(f, caption) && live(f, status) && ink(f, heading) && ink(f, history_age)
    });
    journey.shot_frame("cpu", &live_cpu);

    click(journey, (x + w - 148, y + 26), BUTTON_LEFT);
    let paused = journey.until_frame("paused monitoring", |f| {
        !live(f, status) && frame::max_difference(&live_cpu, f, [x + w - 190, y + 16, 80, 24]) > 50
    });
    journey.key("Left");
    let inspected = journey.until_frame("inspect an older CPU sample", |f| {
        frame::max_difference(&paused, f, caption) > 80
    });
    assert!(
        frame::max_difference(&paused, &inspected, [x + 24, y + 342, w - 120, 180]) > 60,
        "an inspection line appears on the timeline"
    );
    journey.shot_frame("inspection", &inspected);
    journey.key("Escape");
    journey.until_frame("clear inspection without leaving Performance", |f| {
        frame::max_difference(&paused, f, caption) < 5
    });

    let load = [x + 24, y + h - 295, 180, 60];
    let top = journey.until_frame("a CPU graph at the top", |f| ink(f, heading));
    journey.key("End");
    let lower = journey.until_frame("load and scheduling graphs at the bottom", |f| {
        ink(f, load) && frame::max_difference(&top, f, load) > 80
    });
    assert!(
        frame::max_difference(&top, &lower, [x + 24, y + 76, w - 48, 124]) < 5
            && frame::max_difference(&top, &lower, heading) < 5,
        "the resource row and CPU heading stay pinned"
    );
    // With many cores the last processor row can be visible without its
    // section heading. Neither label should be cut by the pinned controls.
    assert!(
        !ink(&lower, [x + 24, y + 264, 180, 6]) && ink(&lower, [x + 24, y + 270, 180, 84]),
        "processor labels start below the scroll viewport edge"
    );
    journey.shot_frame("cpu-lower", &lower);
    journey.key("Home");
    journey.until_frame("return to the aggregate CPU chart", |f| {
        frame::max_difference(&top, f, load) < 5
    });
}

fn resources(journey: &mut Journey, [x, y, w, _]: Rect) -> Frame {
    let title = [x + 152, y + 215, 100, 34];
    let graph = [x + 24, y + 276, 180, 32];
    let mut previous = journey.frame();
    // Focus the CPU card, then step through every remaining card in order.
    click(journey, (x + 124, y + 134), BUTTON_LEFT);
    for resource in ["memory", "disk", "network", "gpu"] {
        journey.key("Tab");
        journey.key("Return");
        previous = journey.until_frame(resource, |f| {
            frame::max_difference(&previous, f, title) > 80
                && frame::max_difference(&previous, f, graph) > 80
        });
        journey.shot_frame(resource, &previous);
        if resource == "memory" {
            // Short history spans the chart even on initial load.
            for left in [x + 36, x + w - 136] {
                assert!(
                    previous
                        .pixels([left, y + 344, 24, 196])
                        .any(|(_, _, [r, g, b])| b > 150 && b.saturating_sub(g) > 35 && b > r)
                );
            }
        }
    }

    // Only the preset selection changes when paused with a short history.
    let axis = [x + w - 216, y + 214, 192, 36];
    click(journey, (x + w - 120, y + 232), BUTTON_LEFT);
    let five = journey.until_frame("five minute preset", |f| {
        frame::max_difference(&previous, f, axis) > 65
    });
    journey.key("Tab");
    journey.key("Return");
    journey.until_frame("fifteen minute preset", |f| {
        frame::max_difference(&five, f, axis) > 65
    })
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
        let header = [x + 24, y + 270, 88, 24];
        assert!(ink(&table, header), "the process name header is visible");
        // Let normal refresh deadlines run while waiting for the first CPU delta.
        let first = journey.until_frame("first CPU percentage", |f| {
            ink(f, [x + 68, y + 112, 52, 34])
        });
        journey.shot_frame("first-reading", &first);
        for offset in [40, 168] {
            assert!(
                ink(&first, [x + offset, y + 151, 28, 48]),
                "first CPU reading spans the card at {offset}"
            );
        }
        let processes =
            journey.until_frame("CPU resource card", |f| ink(f, [x + 176, y + 151, 92, 48]));
        journey.key("Ctrl+Tab");
        journey.until_frame(
            "Performance replaces the table below the resource row",
            |f| frame::max_difference(&processes, f, header) > 80,
        );
        inspect_cpu(journey, content);
        let gpu = resources(journey, content);
        click(journey, (x + 72, y + 232), BUTTON_LEFT);
        let returned = journey.until_frame("Back to Processes", |f| {
            frame::max_difference(&table, f, header) < 5
        });
        assert!(
            !live(&returned, status),
            "switching views keeps monitoring paused"
        );
        journey.key("Ctrl+Tab");
        journey.until_frame("keyboard returns to the last GPU graph", |f| {
            frame::max_difference(&gpu, f, [x + 24, y + 276, 180, 32]) < 5
        });
        journey.key("Ctrl+f");
        journey.until_frame("search returns to Processes", |f| {
            frame::max_difference(&table, f, header) < 5
        });
        click(journey, (x + w - 148, y + 26), BUTTON_LEFT);
        journey.until_frame("resume from Processes", |f| live(f, status));
    });
}

stilra_journey::catalog!(PERFORMANCE);
