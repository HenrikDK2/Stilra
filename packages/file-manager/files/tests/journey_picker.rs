//! The native Files picker: its result protocol (NUL-terminated paths on stdout, exit 0)
//! for every mode, driven through window input.

use std::path::PathBuf;
use stilra_journey::{Clock, Control, Journey, Meta, Options, files_a, frame};

macro_rules! meta {
    ($const:ident, $name:literal, $risk:literal) => {
        const $const: Meta = Meta {
            name: $name,
            risk: $risk,
            doc: "docs/usage/files.md#selection-and-views",
            paths: &["packages/file-manager/files/src/app", "libs/toolkit/ui"],
            clock: Clock::Virtual,
            full_suite_only: false,
            replaces: "python journey files_picker.py (case files-picker)",
        };
    };
}

meta!(
    SINGLE,
    "picker_single",
    "the picker's file type filter, folder navigation or keyboard selection returns the wrong \
     path (or none) for a single-file request"
);
meta!(
    MULTIPLE,
    "picker_multiple",
    "the multiple-file picker accepts with nothing selected or returns the wrong files"
);
meta!(
    CANCEL,
    "picker_cancel",
    "cancelling a populated multiple-file selection still prints paths or exits non-zero"
);
meta!(
    SAVE_HERE,
    "picker_save_here",
    "save-here returns a folder other than the one currently shown"
);
meta!(
    SAVE_FILE,
    "picker_save_file",
    "save-file drops or alters the suggested file name"
);
meta!(
    SAVE_FOCUS,
    "picker_save_focus",
    "Tab loses the save name or a path entry changes the name instead of navigating"
);
meta!(
    REPLACE,
    "picker_replace",
    "saving over an existing file skips the confirmation, or a cancelled confirmation still \
     replaces or returns it"
);
stilra_journey::catalog!(
    SINGLE, MULTIPLE, CANCEL, SAVE_HERE, SAVE_FILE, SAVE_FOCUS, REPLACE
);

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

struct Tree {
    folder: PathBuf,
    empty: PathBuf,
    first: PathBuf,
    second: PathBuf,
}

fn tree(journey: &Journey) -> Tree {
    let folder = journey.home().join("picker");
    let empty = folder.join("empty");
    std::fs::create_dir_all(&empty).expect("fixture folders");
    let (first, second) = (folder.join("a.png"), folder.join("b.png"));

    for path in [&first, &second] {
        std::fs::write(path, PNG).expect("fixture image");
    }

    std::fs::write(folder.join("ignored.txt"), "Excluded by type").expect("fixture text");

    Tree {
        folder,
        empty,
        first,
        second,
    }
}

fn bytes(path: &std::path::Path) -> Vec<u8> {
    std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).to_vec()
}

/// Starts a picker; returns the app and its window content `[left, top, width, height]`.
fn picker(
    journey: &mut Journey,
    mode: &str,
    folder: &std::path::Path,
    name: &str,
) -> (usize, [i32; 4]) {
    let app = files_a::launch_picker(journey, env!("CARGO_BIN_EXE_files"), mode, folder, name);
    let content = journey.window("files").content.expect("laid out");

    (app, content)
}

#[test]
fn picker_single() {
    stilra_journey::run(&SINGLE, Options::default(), |journey: &mut Journey| {
        let f = tree(journey);
        let (app, [left, top, width, height]) = picker(journey, "single", &f.folder, "");
        files_a::listed(journey, app, &f.folder, 3);

        // The file type filter button opens its menu upward; pick JPEG (folders only).
        files_a::click(journey, left + width - 285, top + height - 30);
        files_a::click(journey, left + width - 285, top + height - 68);
        journey.key("Home");
        journey.key("Return");
        files_a::listed(journey, app, &f.empty, 0);
        files_a::click(journey, left + 28, top + 28);
        files_a::listed(journey, app, &f.folder, 1);
        files_a::click(journey, left + 64, top + 28);
        files_a::listed(journey, app, &f.empty, 0);
        files_a::click(journey, left + 100, top + 28);
        files_a::listed(journey, app, &f.folder, 1);

        // Back to PNG by keyboard: the two images and the folder are listed again.
        journey.key("Tab");
        journey.key("Return");
        journey.key("Up");
        journey.key("Return");
        journey.until("Files to paint the 3 PNG rows", |j| {
            String::from_utf8_lossy(&j.app(app).log_bytes()).contains("files-frame n=3 ")
        });
        journey.key("Shift+Tab");
        journey.key("Home");
        journey.key("Return");
        files_a::listed(journey, app, &f.empty, 0);
        journey.key("Alt+Up");
        files_a::listed(journey, app, &f.folder, 3);
        files_a::settle(journey);
        journey.key("Home");
        journey.key("Down");
        journey.key("Shift+Down");
        journey.key("Return");
        files_a::picked(journey, app, &[bytes(&f.second)]);
    });
}

#[test]
fn picker_multiple() {
    stilra_journey::run(&MULTIPLE, Options::default(), |journey: &mut Journey| {
        let f = tree(journey);
        let (app, [left, top, width, height]) = picker(journey, "multiple", &f.folder, "");
        files_a::listed(journey, app, &f.folder, 3);
        let (ax, ay) = (left + width - 50, top + height - 30);
        let bounds = [ax - 6, ay - 6, 12, 12];
        let disabled = journey.until_frame("the picker to show", |_| true);

        // Accept does nothing with an empty selection; it enables once two files are picked.
        files_a::click(journey, ax, ay);
        journey.frames(3);
        assert!(
            journey.app(app).exited().is_none(),
            "accept with nothing selected returned"
        );
        journey.key("Home");
        journey.key("Down");
        journey.key("Shift+Down");
        journey.until_frame("Accept to enable", |f| {
            frame::max_difference(&disabled, f, bounds) > 6
        });
        files_a::click(journey, ax, ay);
        files_a::picked(journey, app, &[bytes(&f.first), bytes(&f.second)]);
    });
}

#[test]
fn picker_cancel() {
    stilra_journey::run(&CANCEL, Options::default(), |journey: &mut Journey| {
        let f = tree(journey);
        let (app, [left, top, width, height]) = picker(journey, "multiple", &f.folder, "");
        files_a::listed(journey, app, &f.folder, 3);
        journey.key("End");
        files_a::click(journey, left + width - 172, top + height - 30);
        files_a::picked(journey, app, &[]);
    });
}

#[test]
fn picker_save_here() {
    stilra_journey::run(&SAVE_HERE, Options::default(), |journey: &mut Journey| {
        let f = tree(journey);
        let (app, [left, top, width, height]) = picker(journey, "save-here", &f.empty, "");
        files_a::listed(journey, app, &f.empty, 0);
        journey.key("Alt+Up");
        files_a::listed(journey, app, &f.folder, 1);
        files_a::click(journey, left + width - 50, top + height - 30);
        let _ = (left, top);
        files_a::picked(journey, app, &[bytes(&f.folder)]);
    });
}

#[test]
fn picker_save_file() {
    stilra_journey::run(&SAVE_FILE, Options::default(), |journey: &mut Journey| {
        let f = tree(journey);
        let name = "notes-é.txt";
        let (app, _) = picker(journey, "save-file", &f.empty, name);
        files_a::listed(journey, app, &f.empty, 0);
        journey.key("Return");
        files_a::picked(journey, app, &[bytes(&f.empty.join(name))]);
    });
}

#[test]
fn picker_save_focus() {
    stilra_journey::run(&SAVE_FOCUS, Options::default(), |journey: &mut Journey| {
        let f = tree(journey);
        let (app, _) = picker(journey, "save-file", &f.folder, "notes.txt");
        files_a::listed(journey, app, &f.folder, 4);

        // Reversing the first Tab returns to the selected suggested name.
        journey.key("Tab");
        journey.key("Shift+Tab");
        journey.text("report");

        // Return in the location bar visits the directory without submitting the name.
        journey.key("Ctrl+l");
        journey.key("Ctrl+a");
        journey.text("empty");
        journey.key("Return");
        files_a::listed(journey, app, &f.empty, 0);
        {
            let matched = files_a::settled_frame(journey);
            journey.shot_frame("save-name", &matched);
        }
        journey.key("Return");
        files_a::picked(journey, app, &[bytes(&f.empty.join("report"))]);
    });
}

#[test]
fn picker_replace() {
    stilra_journey::run(&REPLACE, Options::default(), |journey: &mut Journey| {
        let f = tree(journey);
        let (app, [left, top, width, height]) = picker(journey, "save-file", &f.folder, "a.png");
        files_a::listed(journey, app, &f.folder, 4);
        let (cx, cy) = (left + width / 2, top + height / 2);
        let area = [cx - 210, cy - 68, 420, 135];
        let before = journey.until_frame("the picker to show", |_| true);
        journey.key("Return");
        let confirm = journey.until_frame("the replace confirmation", |f| {
            frame::max_difference(&before, f, area) > 40
        });
        files_a::settle(journey);
        journey.shot("save-replace");
        // Aim inside the trailing actions on the centered one-line confirmation.
        let (accept, cancel) = ((cx + 150, cy + 34), (cx + 40, cy + 34));

        // The old destructive action is inert after a move. Cancel at the
        // new location and reopen to check that the offset was cleared.
        files_a::drag(journey, (cx, cy - 30), (cx + 64, cy - 102));
        files_a::settle(journey);
        files_a::click(journey, accept.0, accept.1);
        files_a::settle(journey);
        assert!(journey.app(app).exited().is_none());
        files_a::click(journey, cancel.0 + 64, cancel.1 - 72);
        journey.until_frame("the confirmation to close", |f| {
            frame::max_difference(&before, f, area) <= 2
        });
        assert_eq!(
            std::fs::read(&f.first).expect("file"),
            PNG,
            "cancel kept the file"
        );
        assert!(
            journey.app(app).exited().is_none(),
            "cancel returned the path"
        );
        journey.key("Return");
        journey.until_frame("the confirmation again", |f| {
            frame::max_difference(&confirm, f, area) <= 2
        });
        files_a::click(journey, accept.0, accept.1);
        files_a::picked(journey, app, &[bytes(&f.first)]);
        let _ = f.second;
    });
}
