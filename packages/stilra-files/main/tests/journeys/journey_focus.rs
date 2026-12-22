//! Switching windows redraws only the keyboard focus ring, never the whole file list.

use stilra_journey::{Control, Frame, Input, Journey, Meta, Options, Pixels, Rect, files_a, frame};

const RING_LIST: Meta = Meta {
    name: "focus_ring_list",
    risk: "the focus ring stays behind in a window that lost the keyboard, does not come back \
           with it, or every window switch redraws the whole file list",
    doc: "docs/usage/files.md#selection-and-views",
    paths: &["packages/stilra-files/main/src/app"],
    replaces: "",
    ..Meta::DEFAULT
};

const RING_GRID: Meta = Meta {
    name: "focus_ring_grid",
    risk: "a tile keeps its focus ring after its window lost the keyboard, or every window \
           switch redraws the whole grid",
    ..RING_LIST
};

const RING_OUT_OF_SIGHT: Meta = Meta {
    name: "focus_ring_out_of_sight",
    risk: "a focus ring scrolled just out of sight reappears in a window without the keyboard",
    paths: &["packages/stilra-files/main/src/app", "libs/facade/app"],
    ..RING_LIST
};

const RING: [u8; 3] = [25, 231, 242];
const CORNER: i32 = 8;

struct Case {
    app: usize,
    files: Option<u32>,
    list: Rect,
    sidebar: Rect,
}

impl Case {
    /// Files beside another window, with the keyboard in Files.
    fn start(journey: &mut Journey, view: &str) -> Self {
        let names: Vec<_> = (0..60).map(|i| format!("file-{i:02}.txt")).collect();
        let folder = files_a::folder(journey, "Focus", &names);
        let app = files_a::launch(
            journey,
            env!("CARGO_BIN_EXE_stilra-files"),
            &folder,
            &format!("files {{\n view = {view}\n sidebar-width = 240\n translucent = no\n}}\n"),
        );
        files_a::listed(journey, app, &folder, names.len());
        let files = journey.focused();
        let client = journey.add_client();
        journey.client(client).create_window("other", 0x20_30_40);
        journey.until_mapped("other");
        journey.frames(60);
        journey.settle();
        let [x, y, w, h] = journey.content("files");
        let case = Self {
            app,
            files,
            list: [x + 240, y + 84, w - 240, h - 114],
            sidebar: [x, y + 52, 240, h - 82],
        };
        case.focus(journey, true);
        case
    }

    fn focus(&self, journey: &mut Journey, files: bool) {
        for key in ["Super+Left", "Super+Right"] {
            if (journey.focused() == self.files) != files {
                journey.key(key);
                journey.frames(60);
                journey.settle();
            }
        }
        assert_eq!(journey.focused() == self.files, files, "window focus");
    }

    /// Frames drawn so far, not counting one for each change of a disk's free space.
    fn paints(&self, journey: &mut Journey) -> usize {
        let log = journey.app(self.app).log();
        let mut spaces = std::collections::HashMap::new();
        let mut changes = 0;
        for reading in log.lines().filter_map(|l| l.strip_prefix("files-free ")) {
            let (mount, free) = reading.split_once(" free=").expect("mount and free space");
            changes += usize::from(spaces.insert(mount, free).is_some_and(|old| old != free));
        }
        let frames = log
            .lines()
            .filter(|l| l.starts_with("files-frame "))
            .count();
        frames.saturating_sub(changes)
    }
}

fn ring(frame: &Frame, area: Rect) -> usize {
    frame.count(area, RING, 8)
}

fn ring_follows_focus(journey: &mut Journey, case: &Case, area: Rect) {
    let focused = journey.until_frame("the ring to show", |f| ring(f, area) >= 10);
    case.focus(journey, false);
    let away = journey.until_frame("the ring to leave with the focus", |f| ring(f, area) == 0);
    let edge = ring_box(&focused, area);
    let stray = focused
        .pixels(area)
        .zip(away.pixels(area))
        .filter(|((_, _, before), (_, _, after))| before != after)
        .find(|&((x, y, _), _)| !on_ring(edge, x, y));
    assert_eq!(stray, None, "more than the ring changed");
    case.focus(journey, true);
    let back = journey.until_frame("the ring to return", |f| ring(f, area) >= 10);
    assert!(files_a::same(&focused, area, &back, area), "ring moved");
}

/// The outer rectangle of the ring in `area`.
fn ring_box(frame: &Frame, area: Rect) -> Rect {
    let mut points = frame
        .pixels(area)
        .filter(|&(_, _, pixel)| frame::distance(pixel, RING) <= 8);
    let (x, y, _) = points.next().expect("a focus ring");
    let [left, top, right, bottom] = points.fold([x, y, x, y], |[l, t, r, b], (x, y, _)| {
        [l.min(x), t.min(y), r.max(x), b.max(y)]
    });

    [left, top, right - left + 1, bottom - top + 1]
}

/// Whether a point lies on the edge of `ring`, in its rounded corners or on the soft pixel
/// around it. The sidebar's narrow focus bar is all edge.
fn on_ring([left, top, width, height]: Rect, x: i32, y: i32) -> bool {
    let across = (x - left).min(left + width - 1 - x);
    let down = (y - top).min(top + height - 1 - y);

    (-1..=1).contains(&across.min(down)) || across.min(down) >= 0 && across.max(down) < CORNER
}

fn focus_ring(journey: &mut Journey, view: &str) {
    let case = Case::start(journey, view);

    // Nothing shows the focus yet, so nothing needs drawing.
    let before = case.paints(journey);
    case.focus(journey, false);
    case.focus(journey, true);
    let after = case.paints(journey);
    assert!(
        after <= before,
        "focus changes drew {} frames",
        after - before
    );

    journey.key("Home");
    ring_follows_focus(journey, &case, case.list);
    journey.key("Tab");
    ring_follows_focus(journey, &case, case.sidebar);
}

#[test]
fn focus_ring_list() {
    stilra_journey::run(&RING_LIST, Options::default(), |journey: &mut Journey| {
        focus_ring(journey, "list");
    });
}

#[test]
fn focus_ring_grid() {
    stilra_journey::run(&RING_GRID, Options::default(), |journey: &mut Journey| {
        focus_ring(journey, "grid");
    });
}

#[test]
fn focus_ring_out_of_sight() {
    stilra_journey::run(
        &RING_OUT_OF_SIGHT,
        Options::default(),
        |journey: &mut Journey| {
            let case = Case::start(journey, "list");
            let [x, y, w, h] = case.list;
            journey.pointer_to(x + w / 2, y + h - 20);
            journey.key("Home");
            let top = journey.until_frame("the ring to show", |f| ring(f, case.list) >= 10);

            journey.input(Input::Wheel { notches: -1 });
            journey.until_frame("the ring to scroll away", |f| ring(f, case.list) == 0);
            case.focus(journey, false);
            journey.input(Input::Wheel { notches: 1 });
            let back = journey.until_frame("the first row to return", |f| {
                files_a::same_within(
                    f,
                    [x + 40, y + 6, 120, 12],
                    &top,
                    [x + 40, y + 6, 120, 12],
                    4,
                )
            });
            assert_eq!(
                ring(&back, case.list),
                0,
                "the ring came back without the keyboard"
            );
        },
    );
}

stilra_journey::catalog!(RING_LIST, RING_GRID, RING_OUT_OF_SIGHT);
