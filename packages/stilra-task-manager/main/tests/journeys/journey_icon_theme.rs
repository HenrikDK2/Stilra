//! The first Task Manager frame with process rows already draws the installed icon theme.
use std::{env, io, os::unix::fs::symlink};
use stilra_journey::{
    Journey, Meta, Options, Pixels, Rect, frame,
    icon_theme::install_icon_theme,
    panel::{write, xdg},
};

const FIRST_ROWS: Meta = Meta {
    name: "first_rows_icon_theme",
    risk: "Task Manager presents its first process rows with fallback glyphs and swaps in the \
           installed icon theme a moment later",
    doc: "docs/usage/apps.md#task-manager",
    paths: &[
        "packages/stilra-task-manager/views/src/table",
        "libs/toolkit/icons",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

const APP_ID: &str = "stilra-task-manager";
const ICON: u32 = 0x20c0a0;

/// One launcher-named worker, blocked on a private pipe for the whole case.
fn worker(journey: &mut Journey) {
    install_icon_theme(&[("apps", "journey-themed", ICON)]);
    write(
        &xdg("XDG_DATA_HOME").join("applications"),
        "org.example.Probe.desktop",
        "[Desktop Entry]\nType=Application\nName=Probe Tool\nExec=tmthemed-one\nIcon=journey-themed\n",
    );
    let executable = env::current_exe().expect("the journey test executable");
    let path = journey.home().join(".tmthemed-one-wrapped");
    symlink(&executable, &path).expect("name the worker");
    journey.launch_piped(
        path.to_str().expect("worker path"),
        &["--exact", "journey_icon_theme::task_manager_worker"],
        &[("STILRA_TASK_MANAGER_WORKER", "pipe")],
    );
}

/// Only worker re-executions wait on stdin; ordinary test enumeration returns.
#[test]
fn task_manager_worker() {
    if env::var("STILRA_TASK_MANAGER_WORKER").as_deref() != Ok("pipe") {
        return;
    }
    io::copy(&mut io::stdin().lock(), &mut io::sink()).expect("wait on the worker pipe");
}

fn themed(frame: &stilra_journey::Frame, list: Rect) -> bool {
    frame
        .pixels(list)
        .filter(|(_, _, pixel)| *pixel == frame::rgb(ICON))
        .count()
        > 150
}

#[test]
fn first_rows_icon_theme() {
    stilra_journey::run(&FIRST_ROWS, Options::default(), |journey: &mut Journey| {
        worker(journey);
        let blank = journey.frame();
        journey.launch(env!("CARGO_BIN_EXE_stilra-task-manager"), &[]);
        journey.until_mapped(APP_ID);
        let [x, y, w, _] = journey.content(APP_ID);
        let list = [x + 24, y + 300, w - 48, 150];
        // Observe row text independently of artwork. A fallback in the first
        // populated frame must fail even if the very next frame has the icon.
        let populated = |frame: &stilra_journey::Frame| {
            let ready = frame
                .pixels([x + 72, y + 304, w / 4 - 56, 32])
                .filter(|(_, _, [r, g, b])| *r > 150 && *g > 150 && *b > 150)
                .count()
                > 12;
            if ready {
                assert!(
                    themed(frame, list),
                    "the first populated frame already has the themed icon"
                );
            }
            ready
        };
        let first = journey.until_frame("the first Task Manager frame", |f| {
            let mapped =
                frame::changed(&blank, f, 8).is_some_and(|area| area[2] > 400 && area[3] > 400);
            if mapped {
                populated(f);
            }
            mapped
        });
        let rows = if populated(&first) {
            first
        } else {
            journey.until_frame("the first process rows", populated)
        };

        journey.shot_frame("first-rows", &rows);

        assert!(
            themed(&rows, list),
            "the first process rows show the themed icon"
        );
    });
}

stilra_journey::catalog!(FIRST_ROWS);
