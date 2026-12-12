//! Drive the live process table without applying a process action.

use std::{env, os::unix::fs::symlink, time::Duration};
use stilra_journey::{
    BUTTON_LEFT, Clock, Control, Frame, Input, Journey, Meta, Options, Pixels, Rect, frame,
    panel::click,
};

const TASK_MANAGER: Meta = Meta {
    name: "task_manager_priority",
    risk: "Filtering hides matching processes, right-click loses a multi-selection, or the \
           priority submenu fails to expose all five levels or closes while crossing the gap",
    doc: "docs/behavior/behavior-surfaces.md#task-manager",
    paths: &["packages/task-manager/task-manager"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "",
};

const APP_ID: &str = "stilra-task-manager";
const BUTTON_RIGHT: u32 = 273;

/// Two identifiable Linux task names, blocked on private pipes for the whole case.
fn workers(journey: &mut Journey) {
    let cat = env::split_paths(&env::var_os("PATH").expect("test path"))
        .map(|dir| dir.join("cat"))
        .find(|path| path.is_file())
        .expect("cat");
    for name in ["tmprobe-one", "tmprobe-two"] {
        let path = journey.home().join(name);
        symlink(&cat, &path).expect("name the worker");
        journey.launch_piped(path.to_str().expect("worker path"), &[], &[]);
    }
}

fn label(frame: &Frame, area: Rect) -> bool {
    frame
        .pixels(area)
        .filter(|(_, _, [r, g, _])| *r > 165 && *g > 85)
        .count()
        > 12
}

#[test]
fn task_manager_priority() {
    stilra_journey::run(&TASK_MANAGER, Options::default(), |journey| {
        workers(journey);
        let app = journey.launch(env!("CARGO_BIN_EXE_stilra-task-manager"), &[]);
        journey.until("Task Manager to map", |j| {
            j.windows()
                .iter()
                .any(|w| w.app_id.as_deref() == Some(APP_ID) && w.content.is_some())
        });
        let [x, y, _, _] = journey.window(APP_ID).content.expect("window content");
        let name = |row| [x + 60, y + 310 + row * 44, 170, 24];
        journey.until_frame("live process names", |f| label(f, name(2)));
        // A CPU percentage needs a second sample. The initial dash is shorter.
        journey.advance(Duration::from_secs(2));
        journey.until_frame("the first CPU reading", |f| {
            label(f, [x + 68, y + 112, 52, 34])
        });
        // Two consecutive readings produce the first segment in the CPU graph.
        journey.advance(Duration::from_secs(2));
        journey.until_frame("CPU history", |f| label(f, [x + 176, y + 151, 92, 48]));
        journey.shot("processes");

        journey.key("Ctrl+f");
        journey.text("tmprobe");
        let filtered = journey.until_frame("only the two matching processes", |f| {
            label(f, name(0)) && label(f, name(1)) && !label(f, name(2))
        });
        let selected = |f: &Frame, row| {
            frame::max_difference(f, &filtered, [x, y + 316 + row * 44, 3, 12]) > 80
        };
        let row = (x + 250, y + 322);
        click(journey, row, BUTTON_LEFT);
        journey.until_frame("one selection marker", |f| {
            selected(f, 0) && !selected(f, 1)
        });
        journey.key("Shift+Down");
        journey.until_frame("both selection markers", |f| {
            selected(f, 0) && selected(f, 1)
        });

        click(journey, row, BUTTON_RIGHT);
        let (left, priority) = (row.0, row.1 + 143);
        let priority_area = [left + 36, priority - 11, 124, 22];
        journey.until_frame("the priority action", |f| label(f, priority_area));
        journey.input(Input::PointerTo {
            x: f64::from(left + 170),
            y: f64::from(priority),
        });
        let choice = |i| [left + 278, priority - 11 + i * 34, 116, 22];
        let menu = journey.until_frame("five priority choices", |f| {
            (0..5).all(|i| label(f, choice(i)))
        });
        assert!(
            selected(&menu, 0) && selected(&menu, 1),
            "right-click retains both workers"
        );
        // Cross the gap as a separate movement, then hover Above normal. Keep
        // the cursor clear of the strip checked for the row's hover fill.
        journey.input(Input::PointerTo {
            x: f64::from(left + 236),
            y: f64::from(priority),
        });
        journey.frames(2);
        journey.input(Input::PointerTo {
            x: f64::from(left + 320),
            y: f64::from(priority + 34),
        });
        let hover = [left + 252, priority + 26, 12, 16];
        journey.until_frame("hover a priority after crossing the menu gap", |f| {
            label(f, choice(1)) && frame::max_difference(&menu, f, hover) > 5
        });
        journey.shot("priority");

        journey.key("Escape");
        journey.until_frame("only the parent menu", |f| {
            label(f, priority_area) && !label(f, choice(0))
        });
        journey.key("Escape");
        journey.until_frame("return to the selected processes", |f| {
            !label(f, priority_area) && selected(f, 0) && selected(f, 1)
        });
        assert!(
            journey.app(app).exited().is_none(),
            "Task Manager stays open"
        );
    });
}

stilra_journey::catalog!(TASK_MANAGER);
