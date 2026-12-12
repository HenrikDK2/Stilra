//! Files Trash: permanent delete and Empty Trash ask for confirmation and then remove the
//! payloads and their trashinfo records, whatever shape the metadata is in.

use std::path::{Path, PathBuf};
use stilra_journey::{
    Clock, Control, Frame, Journey, Meta, Options, Rect, files_a, frame::Pixels, frame::rgb,
};

macro_rules! meta {
    ($const:ident, $name:literal, $risk:literal) => {
        const $const: Meta = Meta {
            name: $name,
            risk: $risk,
            doc: "docs/behavior/behavior-files.md#selection-and-view-geometry",
            paths: &["packages/file-manager/files/src/app", "libs/toolkit/ui"],
            clock: Clock::Virtual,
            full_suite_only: false,
            replaces: "python journey files_drag_trash.py trash_cases (case files-trash)",
        };
    };
}

meta!(
    DELETE,
    "trash_delete",
    "Delete in Trash skips its confirmation, deletes on cancel, or leaves the payload or its \
     trashinfo behind (or removes another record)"
);
meta!(
    EMPTY,
    "trash_empty",
    "Empty Trash deletes on cancel, leaves entries with corrupt or missing metadata behind, \
     keeps offering Empty at Trash (0), or the Trash view still lists the removed entries"
);
stilra_journey::catalog!(DELETE, EMPTY);

/// The card colour of the Empty button (theme `card`), the destructive action colour.
const EMPTY_BUTTON: u32 = 0x315677;
const DESTRUCTIVE: u32 = 0xff8c90;

struct Trash {
    payloads: PathBuf,
    records: PathBuf,
}

/// The seeded Trash of files_drag_trash.py `seed_trash`.
fn seed() -> Trash {
    let data = std::env::var_os("XDG_DATA_HOME").expect("case data home");
    let trash = Path::new(&data).join("Trash");
    let (payloads, records) = (trash.join("files"), trash.join("info"));
    let nested = payloads.join("folder/nested");
    std::fs::create_dir_all(&nested).expect("trash payloads");
    std::fs::create_dir_all(&records).expect("trash info");

    // An orphan payload can fit even when appending ".trashinfo" would exceed NAME_MAX.
    for name in ["regular", &"x".repeat(250)] {
        std::fs::write(payloads.join(name), name).expect("payload");
    }

    std::fs::write(records.join("regular.trashinfo"), b"malformed record").expect("record");
    std::fs::write(records.join("orphan.trashinfo"), b"").expect("record");
    std::fs::write(nested.join("child.txt"), "Permanently remove this tree").expect("payload");
    std::fs::write(
        records.join("folder.trashinfo"),
        "[Trash Info]\nPath=/original/folder\n",
    )
    .expect("record");

    Trash { payloads, records }
}

struct Window {
    app: usize,
    content: Rect,
}

fn open_trash(journey: &mut Journey) -> (Window, Trash, (i32, i32)) {
    let trash = seed();
    let home = journey.home();
    let app = files_a::launch(journey, env!("CARGO_BIN_EXE_files"), &home, "");
    let content = journey.window("files").content.expect("laid out");
    let [x, y, _, _] = content;
    let sidebar = [x, y + 80, 240, 100];
    let frame = journey.until_frame("the Trash row to offer Empty", |f| {
        files_a::first_run(f, sidebar, rgb(EMPTY_BUTTON), 16).is_some()
    });
    let button = files_a::first_run(&frame, sidebar, rgb(EMPTY_BUTTON), 16).expect("button");
    // The Empty button sits on the Trash row, 65 px right of the row's label.
    files_a::click(journey, button.0 - 65, button.1 + 8);
    files_a::listed_dir(journey, app, &trash.payloads);

    (Window { app, content }, trash, (button.0, button.1 + 8))
}

/// The red confirm button of the centred card, if shown.
fn confirm(frame: &Frame, [x, y, w, h]: Rect) -> Option<(i32, i32)> {
    // The destructive action's label ink: the first pixel of that colour in the card.
    let card = [x + w / 2 - 240, y + h / 2 - 80, 480, 200];

    frame
        .pixels(card)
        .find(|&(_, _, pixel)| pixel == rgb(DESTRUCTIVE))
        .map(|(px, py, _)| (px, py))
}

fn confirmed(
    journey: &mut Journey,
    window: &Window,
    what: &str,
    trigger: impl FnOnce(&mut Journey),
) -> (i32, i32) {
    journey.until_frame("the previous confirmation to be gone", |f| {
        confirm(f, window.content).is_none()
    });
    trigger(journey);
    let frame = journey.until_frame(what, |f| confirm(f, window.content).is_some());

    confirm(&frame, window.content).expect("confirm button")
}

fn dismissed(journey: &mut Journey, window: &Window, what: &str) {
    journey.until_frame(what, |f| confirm(f, window.content).is_none());
}

fn entries(directory: &Path) -> usize {
    std::fs::read_dir(directory).map_or(0, Iterator::count)
}

#[test]
fn trash_delete() {
    stilra_journey::run(&DELETE, Options::default(), |journey: &mut Journey| {
        let (window, trash, _) = open_trash(journey);
        let [x, y, _, _] = window.content;
        files_a::click(journey, x + 400, y + 106);
        let (bx, by) = confirmed(journey, &window, "Delete in Trash to ask", |j| {
            j.key("Delete")
        });
        assert!(trash.payloads.join("folder/nested/child.txt").is_file());
        assert!(trash.records.join("folder.trashinfo").is_file());

        files_a::click(journey, bx + 12, by + 3);
        journey.frames(3);
        files_a::until_logged(journey, window.app, "files-op-done kind=delete status=ok");
        files_a::until_logged(journey, window.app, "files-trash label=Trash (2)");
        assert!(
            !trash.payloads.join("folder").exists(),
            "payload folder removed"
        );
        assert!(
            !trash.records.join("folder.trashinfo").exists(),
            "its trashinfo removed"
        );
        assert!(
            trash.records.join("regular.trashinfo").is_file(),
            "other records kept"
        );
        dismissed(journey, &window, "the confirmation to close");
    });
}

#[test]
fn trash_empty() {
    stilra_journey::run(&EMPTY, Options::default(), |journey: &mut Journey| {
        let (window, trash, button) = open_trash(journey);
        let [x, y, _, _] = window.content;
        // The first listing rows, right of the sidebar and above the centred empty caption.
        let rows: Rect = [x + 260, y + 90, 500, 100];
        let blank = |f: &Frame| {
            let corner = f.pixels([rows[0], rows[1], 1, 1]).next().expect("pixel").2;
            f.uniform(rows, corner, 2)
        };

        assert!(!blank(&journey.frame()), "the Trash view lists its entries");
        let (bx, by) = confirmed(journey, &window, "Empty Trash to ask", |j| {
            files_a::click(j, button.0, button.1);
        });

        // Cancel sits left of the red Empty Trash button on the same row.
        files_a::click(journey, bx - 80, by + 4);
        dismissed(journey, &window, "Cancel to dismiss Empty Trash");
        assert_eq!(entries(&trash.payloads), 3, "cancel kept the payloads");

        let (bx, by) = confirmed(journey, &window, "Empty Trash to reopen", |j| {
            files_a::click(j, button.0, button.1);
        });
        assert_eq!(entries(&trash.payloads), 3, "opening the card deleted");
        files_a::click(journey, bx + 12, by + 3);
        files_a::until_logged(
            journey,
            window.app,
            "files-op-done kind=empty-trash status=ok",
        );
        files_a::until_logged(journey, window.app, "files-trash label=Trash (0)");
        assert_eq!(entries(&trash.payloads), 0, "payloads left");
        assert_eq!(
            entries(&trash.records),
            0,
            "records left (corrupt, orphan, folder)"
        );

        let sidebar = [x, y + 80, 240, 100];
        journey.until_frame("Empty to disappear at Trash (0)", |f| {
            files_a::first_run(f, sidebar, rgb(EMPTY_BUTTON), 16).is_none()
        });
        journey.until_frame("the Trash view to drop its rows", blank);
    });
}
