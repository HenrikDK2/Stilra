//! Keyboard navigation must move focus without conflating it with selection.

use stilra_journey::{Clock, Control, Frame, Journey, Meta, Options, Pixels, Rect, files_a, frame};

macro_rules! meta {
    ($id:ident, $name:literal, $risk:literal, $replaces:literal) => {
        const $id: Meta = Meta {
            name: $name,
            risk: $risk,
            doc: "docs/usage/files.md#selection-and-views",
            paths: &["packages/file-manager/files/src/app"],
            clock: Clock::Virtual,
            full_suite_only: false,
            replaces: $replaces,
        };
    };
}

meta!(
    FOCUS_ORDER,
    "focus_cycling_order",
    "Tab skips a pane, traps focus in the path editor or leaves multiple focus rings",
    "focus_cycling_order unit test stub"
);
meta!(
    GRID_ARROWS,
    "grid_arrow_navigation",
    "horizontal grid arrows fail to move the cursor or change selection with Ctrl held",
    ""
);
meta!(
    TOGGLE,
    "cursor_selection_toggle",
    "Ctrl+Space fails to toggle only the focused item or pointer input leaves a focus ring",
    ""
);

meta!(
    SORT,
    "sort_preserves_keyboard_range",
    "Reversing the name order moves keyboard focus and the range anchor to another file",
    ""
);

meta!(
    FILTER,
    "filter_restores_keyboard_focus",
    "Leaving a filter places keyboard focus on a different file from the original selection",
    ""
);

const FOCUS: [u8; 3] = [25, 231, 242];
const PILL: [u8; 3] = [43, 82, 125];

fn start(journey: &mut Journey, view: &str) -> Rect {
    // Enough rows to exercise retained Details painting too.
    let names: Vec<_> = (0..40).map(|i| format!("file-{i:02}.txt")).collect();
    let folder = files_a::folder(journey, "Keyboard", &names);
    let app = files_a::launch(
        journey,
        env!("CARGO_BIN_EXE_files"),
        &folder,
        &format!("files {{\n view = {view}\n sidebar-width = 240\n}}\n"),
    );
    files_a::listed(journey, app, &folder, names.len());

    journey.window("files").content.expect("laid out")
}

fn ring(frame: &Frame, area: Rect) -> Option<Rect> {
    let mut points = frame
        .pixels(area)
        .filter(|&(_, _, pixel)| frame::distance(pixel, FOCUS) <= 8);
    let (x, y, _) = points.next()?;
    let [left, top, right, bottom] = points.fold([x, y, x, y], |[l, t, r, b], (x, y, _)| {
        [l.min(x), t.min(y), r.max(x), b.max(y)]
    });

    Some([left, top, right - left + 1, bottom - top + 1])
}

fn focus_in(journey: &mut Journey, areas: [Rect; 3], expected: usize) {
    journey.until_frame("exactly the expected pane has keyboard focus", |f| {
        areas.iter().enumerate().all(|(index, &area)| {
            let pixels = f.count(area, FOCUS, 8);

            if index == expected {
                pixels >= 10
            } else {
                pixels == 0
            }
        })
    });
}

fn selected(frame: &Frame, item: Rect) -> bool {
    frame.count(item, PILL, 4) >= 20
}

fn focused_item(journey: &mut Journey, area: Rect) -> Rect {
    let frame = journey.until_frame("the selected item has keyboard focus", |f| {
        ring(f, area).is_some_and(|item| selected(f, item))
    });
    ring(&frame, area).expect("keyboard focus ring")
}

#[test]
fn focus_cycling_order() {
    stilra_journey::run(&FOCUS_ORDER, Options::default(), |journey: &mut Journey| {
        let [x, y, w, h] = start(journey, "list");
        let areas = [
            [x + 130, y + 10, w - 354, 32],
            [x, y + 52, 240, h - 82],
            [x + 240, y + 84, w - 240, h - 114],
        ];
        journey.key("Home");
        focus_in(journey, areas, 2);

        // The existing list-to-sidebar and path-to-list transitions define the cycle.
        for (key, pane) in [
            ("Tab", 1),
            ("Tab", 0),
            ("Tab", 2),
            ("Shift+Tab", 0),
            ("Shift+Tab", 1),
            ("Shift+Tab", 2),
            ("Ctrl+l", 0),
            ("Tab", 2),
        ] {
            journey.key(key);
            focus_in(journey, areas, pane);
        }
        journey.shot("details-keyboard-focus");
    });
}

#[test]
fn grid_arrow_navigation() {
    stilra_journey::run(&GRID_ARROWS, Options::default(), |journey: &mut Journey| {
        let [x, y, w, h] = start(journey, "grid");
        let grid = [x + 240, y + 52, w - 240, h - 82];
        journey.key("Home");
        let first = focused_item(journey, grid);

        // A first-column Left stays put rather than wrapping around.
        journey.key("Ctrl+Left");
        files_a::settle(journey);
        assert_eq!(ring(&journey.frame(), grid), Some(first));

        journey.key("Ctrl+Right");
        let next = journey.until_frame("Right moves to the adjacent tile", |f| {
            ring(f, grid).is_some_and(|r| r[0] > first[0] && r[1] == first[1]) && selected(f, first)
        });
        let second = ring(&next, grid).expect("second tile");
        assert!(
            !selected(&next, second),
            "Ctrl+Right selected the second tile"
        );

        journey.key("Ctrl+Down");
        journey.until_frame("Down moves to the same column below", |f| {
            ring(f, grid).is_some_and(|r| r[0] == second[0] && r[1] > second[1])
                && selected(f, first)
        });
        journey.key("Ctrl+Up");
        journey.until_frame("Up returns to the second tile", |f| {
            ring(f, grid) == Some(second) && selected(f, first)
        });
        journey.key("Ctrl+Left");
        journey.until_frame("Left returns the cursor to the original tile", |f| {
            ring(f, grid) == Some(first) && selected(f, first) && !selected(f, second)
        });
        journey.key("Right");
        journey.until_frame("unmodified Right replaces selection", |f| {
            ring(f, grid) == Some(second) && !selected(f, first) && selected(f, second)
        });
        journey.key("Shift+Left");
        journey.until_frame("Shift+Left extends selection back to the first tile", |f| {
            ring(f, grid) == Some(first) && selected(f, first) && selected(f, second)
        });
        journey.shot("grid-keyboard-focus");

        files_a::click(journey, first[0] + first[2] / 2, first[1] + first[3] / 2);
        journey.until_frame("pointer selection has no keyboard focus ring", |f| {
            ring(f, grid).is_none() && selected(f, first) && !selected(f, second)
        });
        journey.shot("grid-pointer-selection");
    });
}

#[test]
fn cursor_selection_toggle() {
    stilra_journey::run(&TOGGLE, Options::default(), |journey: &mut Journey| {
        let [x, y, w, h] = start(journey, "list");
        let details = [x + 240, y + 84, w - 240, h - 114];
        journey.key("Home");
        let first = focused_item(journey, details);

        // Use Down so this toggle case doesn't depend on the horizontal grid fix.
        journey.key("Ctrl+Down");
        let next = journey.until_frame("cursor moves without replacing selection", |f| {
            ring(f, details).is_some_and(|r| r[1] > first[1]) && selected(f, first)
        });
        let second = ring(&next, details).expect("second row");
        assert!(
            !selected(&next, second),
            "Ctrl+Down selected the second row"
        );

        journey.key("Ctrl+space");
        journey.until_frame(
            "Ctrl+Space adds the cursor without clearing the first row",
            |f| ring(f, details) == Some(second) && selected(f, first) && selected(f, second),
        );
        journey.shot("details-multiple-selection");
        journey.key("Ctrl+space");
        journey.until_frame("Ctrl+Space removes only the cursor row", |f| {
            ring(f, details) == Some(second) && selected(f, first) && !selected(f, second)
        });
        files_a::click(journey, x + 280, y + 100);
        journey.until_frame("pointer selection has no keyboard focus ring", |f| {
            ring(f, details).is_none() && selected(f, first) && !selected(f, second)
        });
        journey.shot("details-pointer-selection");
    });
}

fn small_folder(journey: &mut Journey) -> Rect {
    let names = ["alpha", "beta", "gamma"].map(String::from);
    let folder = files_a::folder(journey, "Sort", &names);
    let app = files_a::launch(
        journey,
        env!("CARGO_BIN_EXE_files"),
        &folder,
        "files {\n view = list\n sidebar-width = 240\n list-size = 42\n}\n",
    );
    files_a::listed(journey, app, &folder, names.len());
    journey.window("files").content.expect("laid out")
}

#[test]
fn sort_preserves_keyboard_range() {
    stilra_journey::run(&SORT, Options::default(), |journey: &mut Journey| {
        let [x, y, w, h] = small_folder(journey);
        let details = [x + 240, y + 84, w - 240, h - 114];
        let row = |index| [x + 250, y + 96 + 42 * index, 100, 16];
        journey.key("Home");
        focused_item(journey, details);

        // Alpha moves to the bottom. Shift+Up should extend from there to beta.
        files_a::click(journey, x + 280, y + 68);
        journey.until_frame("alpha is selected at the bottom", |frame| {
            selected(frame, row(2)) && !selected(frame, row(0))
        });
        journey.key("Shift+Up");
        // Shift alone can restore the keyboard ring before Up changes selection.
        let frame = journey.until_frame("the selection changes after Shift+Up", |frame| {
            ring(frame, details).is_some() && (selected(frame, row(1)) || !selected(frame, row(2)))
        });
        journey.shot("sorted-keyboard-range");
        assert!(selected(&frame, row(1)), "Shift+Up missed beta");
        assert!(selected(&frame, row(2)), "lost the anchor at alpha");
        assert!(!selected(&frame, row(0)), "included gamma");
    });
}

#[test]
fn filter_restores_keyboard_focus() {
    stilra_journey::run(&FILTER, Options::default(), |journey: &mut Journey| {
        let [x, y, w, h] = small_folder(journey);
        let details = [x + 240, y + 84, w - 240, h - 114];
        journey.key("End");
        let last = focused_item(journey, details);

        journey.key("z");
        journey.until_frame("no file matches the filter", |frame| {
            ring(frame, details).is_none() && !selected(frame, last)
        });
        journey.key("Escape");
        let frame = journey.until_frame("selection and keyboard focus return", |frame| {
            selected(frame, last) && ring(frame, details).is_some()
        });
        assert_eq!(ring(&frame, details), Some(last));
        journey.shot("filter-restored-focus");
    });
}

stilra_journey::catalog!(FOCUS_ORDER, GRID_ARROWS, TOGGLE, SORT, FILTER);
