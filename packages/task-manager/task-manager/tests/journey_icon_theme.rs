//! The first Task Manager frame with process rows already draws the installed icon theme.
use std::{env, io, os::unix::fs::symlink};
use stilra_journey::{
    Clock, Control, Journey, Meta, Options, Pixels, Rect, frame,
    icon_theme::install_icon_theme,
    panel::{write, xdg},
};

const FIRST_ROWS: Meta = Meta {
    name: "first_rows_icon_theme",
    risk: "Task Manager presents its first process rows with fallback glyphs and swaps in the \
           installed icon theme a moment later",
    doc: "docs/usage/apps.md#task-manager",
    paths: &[
        "packages/task-manager/task-manager/src/table",
        "libs/toolkit/icons/src",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "",
};

const APP_ID: &str = "stilra-task-manager";
const ICON: u32 = 0x20c0a0;

/// One launcher-named worker, blocked on a private pipe for the whole case.
fn worker(journey: &mut Journey) {
    install_icon_theme(&[("apps", "journey-themed", ICON)]);
    write(
        &xdg("XDG_DATA_HOME").join("applications"),
        "org.example.Probe.desktop",
        "[Desktop Entry]\nType=Application\nName=Probe Tool\nExec=tmprobe-one\nIcon=journey-themed\n",
    );
    let executable = env::current_exe().expect("the journey test executable");
    let path = journey.home().join(".tmprobe-one-wrapped");
    symlink(&executable, &path).expect("name the worker");
    journey.launch_piped(
        path.to_str().expect("worker path"),
        &["--exact", "task_manager_worker"],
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
        journey.until("Task Manager to map", |j| {
            j.windows()
                .iter()
                .any(|w| w.app_id.as_deref() == Some(APP_ID) && w.content.is_some())
        });
        let [x, y, w, _] = journey.window(APP_ID).content.expect("window content");
        let list = [x + 24, y + 300, w - 48, 150];
        let first = journey.until_frame("the first Task Manager frame", |f| {
            frame::changed(&blank, f, 8).is_some_and(|area| area[2] > 400 && area[3] > 400)
        });
        let rows = journey.until_frame("the first process rows", |f| {
            themed(f, list) || frame::max_difference(&first, f, list) > 30
        });
        journey.shot_frame("first-rows", &rows);

        assert!(
            themed(&rows, list),
            "the first process rows show the themed icon"
        );
    });
}

stilra_journey::catalog!(FIRST_ROWS);
