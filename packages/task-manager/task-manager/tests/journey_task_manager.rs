//! Drive the live process table without applying a process action.

use std::{env, io, os::unix::fs::symlink, time::Duration};
use stilra_journey::{
    BUTTON_LEFT, Clock, Control, Frame, Input, Journey, Meta, Options, Pixels, Rect, frame,
    panel::{click, png, write, xdg},
};

const TASK_MANAGER: Meta = Meta {
    name: "task_manager_priority",
    risk: "A sleeping worker loses its running status or launcher icon, filtering hides matches, \
           right-click loses a multi-selection, or the \
           priority submenu closes while crossing the gap, or keyboard and pointer input \
           cannot select rows and resize columns",
    doc: "docs/usage/apps.md#task-manager",
    paths: &["packages/task-manager/task-manager"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "",
};

const KEY_LEFTSHIFT: u32 = 42;
const APP_ID: &str = "stilra-task-manager";
const BUTTON_RIGHT: u32 = 273;

/// Two identifiable Linux task names, blocked on private pipes for the whole case.
fn workers(journey: &mut Journey) {
    let executable = env::current_exe().expect("the journey test executable");
    let icon = journey.home().join("probe.png");
    png(&icon, 20, 20, &[[0, 255, 255]]);
    write(
        &xdg("XDG_DATA_HOME").join("applications"),
        "org.example.Probe.desktop",
        &format!(
            "[Desktop Entry]\nType=Application\nName=Probe Tool\nExec=tmprobe-one\nIcon={}\n",
            icon.display()
        ),
    );
    for name in [".tmprobe-one-wrapped", "tmprobe-two"] {
        let path = journey.home().join(name);
        symlink(&executable, &path).expect("name the worker");
        journey.launch_piped(
            path.to_str().expect("worker path"),
            &["--exact", "task_manager_worker"],
            &[("STILRA_TASK_MANAGER_WORKER", "pipe")],
        );
    }
}

/// Only worker re-executions wait on stdin; ordinary test enumeration returns.
#[test]
fn task_manager_worker() {
    if env::var("STILRA_TASK_MANAGER_WORKER").as_deref() != Ok("pipe") {
        return;
    }
    io::copy(&mut io::stdin().lock(), &mut io::sink()).expect("wait on the worker pipe");
}

fn label(frame: &Frame, area: Rect) -> bool {
    frame
        .pixels(area)
        .filter(|(_, _, [r, g, _])| *r > 165 && *g > 85)
        .count()
        > 12
}

/// Use the visible PID column as a reference. Both short worker names
/// finish before this strip even when the name column is narrowed.
fn resize_columns(journey: &mut Journey, [x, y, w, _]: Rect) {
    let pid = |frame: &Frame| {
        frame
            .pixels([x + 200, y + 312, w / 3 - 200, 20])
            .filter(|(_, _, [r, g, _])| *r > 145 && *g > 145)
            .map(|(x, _, _)| x)
            .min()
    };
    let original = pid(&journey.frame()).expect("first worker PID");
    journey.key("Shift+Tab");
    journey.key("Home");
    journey.key("Ctrl+Left");
    journey.key("Ctrl+Left");
    journey.until_frame("keyboard narrows the name column", |frame| {
        pid(frame).is_some_and(|x| x < original - 8)
    });
    journey.key("Ctrl+0");
    journey.until_frame("reset keyboard resize", |frame| {
        pid(frame) == Some(original)
    });

    let divider = x + 24 + ((w - 48) * 28 + 50) / 100 - 12;
    let drag = |x| Input::PointerTo {
        x: f64::from(x),
        y: f64::from(y + 282),
    };
    journey.input(drag(divider));
    journey.frames(2);
    journey.input(Input::Button {
        code: BUTTON_LEFT,
        down: true,
    });
    journey.input(drag(divider - 50));
    journey.input(Input::Button {
        code: BUTTON_LEFT,
        down: false,
    });
    journey.until_frame("drag moves the PID column with its divider", |frame| {
        pid(frame).is_some_and(|x| x.abs_diff(original - 50) <= 2)
    });
    journey.key("Ctrl+0");
    journey.until_frame("reset dragged column", |frame| pid(frame) == Some(original));
}

fn check_worker_identity(journey: &mut Journey, content: Rect, name: impl Fn(i32) -> Rect) {
    let [x, y, _, _] = content;
    journey.key("Ctrl+f");
    journey.text("tmprobe");
    let workers = journey.until_frame("both workers by kernel name", |f| {
        label(f, name(0)) && label(f, name(1)) && !label(f, name(2))
    });
    let status_x = x + 24 + (content[2] - 48) * 36 / 100;
    for row in 0..2 {
        let running = workers
            .pixels([status_x, y + 310 + row * 44, 12, 24])
            .filter(|(_, _, [r, g, b])| *g > r.saturating_add(50) && *g > b.saturating_add(25))
            .count();
        assert!(running > 12, "worker waiting for input shows Running");
    }
    journey.key("Ctrl+a");
    journey.text("probe tool");
    {
        let frame = journey.until_frame(
            "wrapped worker by launcher name with its installed icon",
            |f| {
                let cyan = f
                    .pixels([x + 24, y + 310, 24, 24])
                    .filter(|(_, _, [r, g, b])| *r < 40 && *g > 220 && *b > 220)
                    .count();
                label(f, name(0)) && !label(f, name(1)) && cyan > 200
            },
        );
        journey.shot_frame("wrapped-worker", &frame);
    }
    journey.key("Ctrl+a");
    journey.text("tmprobe");
}

fn select_range(journey: &mut Journey, row: (i32, i32), selected: impl Fn(&Frame, i32) -> bool) {
    journey.send_key(KEY_LEFTSHIFT, true);
    click(journey, row, BUTTON_LEFT);
    journey.send_key(KEY_LEFTSHIFT, false);
    journey.until_frame("one selection marker", |f| {
        selected(f, 0) && !selected(f, 1)
    });
    journey.key("Shift+Down");
    journey.until_frame("Shift+Down extends the first Shift-click", |f| {
        selected(f, 0) && selected(f, 1)
    });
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
        let content = journey.window(APP_ID).content.expect("window content");
        let [x, y, _, _] = content;
        // Selected filter labels use the amber accent instead of grey.
        let selected = |f: &Frame, left| {
            f.pixels([x + left, y + 220, 90, 24])
                .filter(|(_, _, [r, _, b])| r.saturating_sub(*b) > 80)
                .count()
                > 12
        };
        journey.until_frame("Applications selected on launch", |f| selected(f, 140));
        click(journey, (x + 70, y + 232), BUTTON_LEFT);
        journey.until_frame("All processes selected", |f| selected(f, 30));
        let name = |row| [x + 60, y + 310 + row * 44, 170, 24];
        journey.until_frame("live process names", |f| label(f, name(2)));
        // A CPU percentage needs a second sample. The initial dash is shorter.
        journey.advance(Duration::from_secs(2));
        journey.until_frame("the first CPU reading", |f| {
            label(f, [x + 68, y + 112, 52, 34])
        });
        // Two consecutive readings produce the first segment in the CPU graph.
        journey.advance(Duration::from_secs(2));
        {
            let frame =
                journey.until_frame("CPU history", |f| label(f, [x + 176, y + 151, 92, 48]));
            journey.shot_frame("processes", &frame);
        }

        // Pause to extend the first range without an intervening sample refresh.
        click(journey, (x + content[2] - 148, y + 26), BUTTON_LEFT);
        check_worker_identity(journey, content, name);
        let filtered = journey.until_frame("only the two matching processes", |f| {
            label(f, name(0)) && label(f, name(1)) && !label(f, name(2))
        });
        let selected = |f: &Frame, row| {
            frame::max_difference(f, &filtered, [x, y + 316 + row * 44, 3, 12]) > 80
        };
        let row = (x + 250, y + 322);
        select_range(journey, row, selected);

        click(journey, row, BUTTON_RIGHT);
        let (left, priority) = (row.0, row.1 + 136);
        let priority_area = [left + 36, priority - 11, 124, 22];
        journey.until_frame("the priority action", |f| label(f, priority_area));
        journey.input(Input::PointerTo {
            x: f64::from(left + 170),
            y: f64::from(priority),
        });
        let choice = |i| [left + 278, priority - 11 + i * 32, 116, 22];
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
            y: f64::from(priority + 32),
        });
        let hover = [left + 252, priority + 26, 12, 16];
        {
            let frame = journey.until_frame("hover a priority after crossing the menu gap", |f| {
                label(f, choice(1)) && frame::max_difference(&menu, f, hover) > 5
            });
            journey.shot_frame("priority", &frame);
        }

        journey.key("Escape");
        journey.until_frame("only the parent menu", |f| {
            label(f, priority_area) && !label(f, choice(0))
        });
        journey.key("Escape");
        journey.until_frame("return to the selected processes", |f| {
            !label(f, priority_area) && selected(f, 0) && selected(f, 1)
        });
        journey.key("Ctrl+Down");
        journey.key("Ctrl+space");
        let toggled = journey.until_frame("toggle the second selection", |f| {
            // Ignore the inset keyboard focus ring on the now unselected row.
            frame::max_difference(f, &filtered, [x, y + 360, 1, 12]) < 80
        });
        assert!(
            selected(&toggled, 0),
            "moving the cursor preserves the first selection"
        );
        journey.key("Ctrl+space");
        journey.until_frame("restore the second selection", |f| {
            selected(f, 0) && selected(f, 1)
        });
        resize_columns(journey, content);
        assert!(
            journey.app(app).exited().is_none(),
            "Task Manager stays open"
        );
    });
}

const COPY_DETAIL: Meta = Meta {
    name: "task_manager_copy_detail",
    risk: "Details copies another property or the entire command line instead of the focused process name",
    ..TASK_MANAGER
};

#[test]
fn task_manager_copy_detail() {
    stilra_journey::run(&COPY_DETAIL, Options::default(), |j| {
        workers(j);
        j.launch(env!("CARGO_BIN_EXE_stilra-task-manager"), &[]);
        j.until("task manager", |j| {
            j.windows()
                .iter()
                .any(|w| w.app_id.as_deref() == Some(APP_ID) && w.content.is_some())
        });
        let [x, y, _, _] = j.window(APP_ID).content.expect("content");
        click(j, (x + 70, y + 232), BUTTON_LEFT);
        j.key("Ctrl+f");
        j.text("tmprobe-two");
        j.until_frame("one matching worker", |f| {
            label(f, [x + 60, y + 310, 170, 24]) && !label(f, [x + 60, y + 354, 170, 24])
        });
        j.key("Down");
        j.key("Return");
        j.key("Tab");
        j.key("Tab");
        j.key("Return");
        j.until_frame("copy status in Details", |f| label(f, [850, 205, 50, 45]));
        let paste = j.launch("wl-paste", &["--type", "text/plain"]);
        assert!(j.until_exit(paste), "{}", j.app(paste).log());
        assert_eq!(j.app(paste).log().trim(), "tmprobe-two");
        j.shot("process-name");
    });
}

stilra_journey::catalog!(TASK_MANAGER, COPY_DETAIL);
