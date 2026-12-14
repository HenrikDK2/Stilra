//! Tiles land in the exact rectangles the layout and gaps say, and tile drags drop
//! into the slot their preview shows.
//!
//! Python's `window_tiling` read foot's outline from the frame on a 1920x1080 output
//! with the panel at its left edge; the fixture output has no panel, so the expected
//! rectangles are the same formulas over the whole output. Geometry comes from the
//! compositor's layout; the preview is read from pixels like the Python case did.

use stilra_journey::{Clock, Control, Frame, Input, Journey, KEY_LEFTMETA, Meta, Options, frame};

const WINDOWS_TILING_SPLIT: Meta = Meta {
    name: "windows_tiling_split",
    risk: "a second window does not split the output in exact halves, or a Super-drag of \
           the only tile with Shift neither previews nor drops back into its full slot",
    doc: "docs/usage/desktop.md#floating",
    paths: &["packages/wm/wm/src/state", "packages/wm/wm-core/src/layout"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey window_tiling.py normal_default and center_drop (case windows; \
               foot replaced by in-process test clients)",
};

const WINDOWS_TILING_GAPS: Meta = Meta {
    name: "windows_tiling_gaps",
    risk: "inner or outer gaps put a tile edge off by a pixel beside the output edge or \
           another tile",
    doc: "docs/usage/desktop.md#floating",
    paths: &["packages/wm/wm-core/src/layout"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey window_tiling.py tile_gaps (case windows; gaps at start \
               instead of a live reload)",
};

const WINDOWS_TILING_ZONES: Meta = Meta {
    name: "windows_tiling_zones",
    risk: "a Shift tile drag highlights the wrong zone or drops elsewhere, jumps away from \
           the pointer when grabbed again, or a plain drag and keyboard nudge stop moving \
           the dropped window",
    doc: "docs/usage/desktop.md#floating",
    paths: &[
        "packages/wm/wm/src/state",
        "packages/wm/wm/src/input",
        "packages/wm/wm-input/src",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey window_tiling.py check_zones, repeat_zone_drop and \
               move_after_drop (case windows; foot replaced by an in-process test client)",
};

const KEY_LEFTSHIFT: u32 = 42;
const GAP: i32 = 11;

/// Python's inclusive `(left, top, right, bottom)` box as a `[x, y, w, h]` rect.
fn boxed(left: i32, top: i32, right: i32, bottom: i32) -> [i32; 4] {
    [left, top, right - left + 1, bottom - top + 1]
}

fn open(journey: &mut Journey, client: wm::testing::ClientId, app_id: &str) -> [i32; 4] {
    let count = journey.windows().len();
    journey.client(client).create_window(app_id, 0x20_60_c0);
    journey.until(&format!("{app_id} to tile"), |journey| {
        journey.windows().len() > count && journey.window(app_id).rect.is_some()
    });
    journey.frames(1);

    rect(journey, app_id)
}

fn rect(journey: &Journey, app_id: &str) -> [i32; 4] {
    journey.window(app_id).rect.expect("laid out")
}

fn to(journey: &mut Journey, (x, y): (i32, i32)) {
    journey.input(Input::PointerTo {
        x: f64::from(x),
        y: f64::from(y),
    });
    journey.frames(1);
}

fn key(journey: &mut Journey, code: u32) {
    for down in [true, false] {
        journey.send_key(code, down);
    }

    journey.frames(1);
}

/// Presses the left button at `at`, with Super held when `modifier`.
fn grab(journey: &mut Journey, at: (i32, i32), modifier: bool) {
    if modifier {
        journey.send_key(KEY_LEFTMETA, true);
    }

    to(journey, at);
    journey.input(Input::Button {
        code: stilra_journey::BUTTON_LEFT,
        down: true,
    });
    journey.frames(1);
}

fn release(journey: &mut Journey, modifier: bool) {
    journey.input(Input::Button {
        code: stilra_journey::BUTTON_LEFT,
        down: false,
    });

    if modifier {
        journey.send_key(KEY_LEFTMETA, false);
    }

    journey.until("the drop to settle", |journey| journey.animation().settled);
}

/// The preview rim covers `target`'s edges and leaves `outside` untouched.
fn preview(shot: &Frame, before: &Frame, target: [i32; 4], outside: &[(i32, i32)]) -> bool {
    let [x, y, w, h] = target;
    let pixel = |frame: &Frame, (px, py): (i32, i32)| frame.rgb(px as usize, py as usize);
    let inside = [(x, y + 32), (x + w - 1, y + 32), (x + 32, y + h - 1)];

    inside
        .iter()
        .all(|&point| frame::distance(pixel(shot, point), pixel(before, point)) > 8)
        && outside
            .iter()
            .all(|&point| pixel(shot, point) == pixel(before, point))
}

#[test]
fn windows_tiling_split() {
    let options = Options {
        config: "gaps {\n inner = 0\n outer = 0\n}\n".into(),
        ..Options::default()
    };
    stilra_journey::run(&WINDOWS_TILING_SPLIT, options, |journey| {
        let client = journey.add_client();
        let baseline = open(journey, client, "tile-a");
        let shot = journey.frame();
        assert_eq!(
            baseline,
            [0, 0, shot.width as i32, shot.height as i32],
            "one window fills the output"
        );
        let [left, top, width, height] = baseline;
        let middle = left + width / 2;

        open(journey, client, "tile-b");
        assert_eq!(
            rect(journey, "tile-b"),
            [left, top, middle - left, height],
            "the second window takes the left half"
        );
        assert_eq!(
            rect(journey, "tile-a"),
            [middle, top, left + width - middle, height],
            "the first window takes the right half"
        );
        journey.key("Super+Right");
        journey.frames(1);
        let focused = journey.focused();
        assert_eq!(
            focused,
            Some(journey.window("tile-a").id),
            "Super+Right focuses it"
        );

        journey.key("Super+2");
        open(journey, client, "tile-c");
        let center = (left + width / 2, top + height / 2);
        grab(journey, center, true);
        to(journey, (center.0 + 4, center.1));
        let lifted = rect(journey, "tile-c");
        assert!(
            journey.window("tile-c").floating && lifted[2] < width,
            "the dragged tile floats over its slot: {lifted:?}"
        );
        let before = journey.frame();
        journey.send_key(KEY_LEFTSHIFT, true);
        journey.until_frame("Shift to preview the center slot", |shot| {
            preview(shot, &before, baseline, &[])
        });
        journey.send_key(KEY_LEFTSHIFT, false);
        release(journey, true);
        assert_eq!(
            rect(journey, "tile-c"),
            baseline,
            "the drop fills the shown slot"
        );
        assert!(
            !journey.window("tile-c").floating,
            "the dropped window tiles"
        );
    });
}

#[test]
fn windows_tiling_gaps() {
    let options = Options {
        config: format!("gaps {{\n inner = {GAP}\n outer = {GAP}\n}}\n"),
        ..Options::default()
    };

    stilra_journey::run(&WINDOWS_TILING_GAPS, options, |journey| {
        let client = journey.add_client();
        let shot = journey.frame();
        let (left, top) = (0, 0);
        let (right, bottom) = (shot.width as i32 - 1, shot.height as i32 - 1);

        for app_id in ["gap-a", "gap-b", "gap-c"] {
            open(journey, client, app_id);
        }

        let split_x = left + GAP + (right - left + 1 - 3 * GAP) / 2;
        let split_y = top + GAP + (bottom - top + 1 - 3 * GAP) / 2;
        let master = boxed(left + GAP, top + GAP, split_x - 1, bottom - GAP);
        let upper = boxed(split_x + GAP, top + GAP, right - GAP, split_y - 1);
        let lower = boxed(split_x + GAP, split_y + GAP, right - GAP, bottom - GAP);
        let mut rects: Vec<_> = ["gap-a", "gap-b", "gap-c"]
            .iter()
            .map(|app_id| rect(journey, app_id))
            .collect();
        rects.sort();
        let mut expected = vec![master, upper, lower];
        expected.sort();
        assert_eq!(rects, expected, "master and stack tiles keep exact gaps");
        for app_id in ["gap-a", "gap-b", "gap-c"] {
            let window = journey.window(app_id);
            assert_eq!(
                window.content, window.rect,
                "handle mode adds no invisible border"
            );
        }
    });
}

#[test]
fn windows_tiling_zones() {
    let layout = "layout journey {\n columns = 25% 50% 25%\n fill = middle, left, right\n \
                  extra = right\n}\n";
    let options = Options {
        config: format!("{layout}gaps {{\n inner = {GAP}\n outer = {GAP}\n}}\n"),
        ..Options::default()
    };

    stilra_journey::run(&WINDOWS_TILING_ZONES, options, |journey| {
        let client = journey.add_client();
        let placed = open(journey, client, "zone-a");
        let shot = journey.frame();
        let (left, top) = (0, 0);
        let (right, bottom) = (shot.width as i32 - 1, shot.height as i32 - 1);
        let available = right - left + 1 - 4 * GAP;
        let starts = [
            left + GAP,
            left + 2 * GAP + available / 4,
            left + 3 * GAP + 3 * available / 4,
        ];
        assert_eq!(
            placed[0], starts[0],
            "the outer gap places the first window"
        );

        // Shift during a Super-drag shows the zone under the pointer; the drop takes it.
        let target = boxed(starts[2], top + GAP, right - GAP, bottom - GAP);
        let outside = [
            (starts[0], top + GAP + 32),
            (starts[1], top + GAP + 32),
            (starts[2] - 1, top + GAP + 32),
        ];
        let center = (placed[0] + placed[2] / 2, placed[1] + placed[3] / 2);
        grab(journey, center, true);
        let before = journey.frame();
        key(journey, KEY_LEFTSHIFT);
        to(journey, ((starts[2] + right) / 2, (top + 3 * bottom) / 4));
        journey.until_frame("Shift drag to highlight only the right zone", |shot| {
            preview(shot, &before, target, &outside)
        });
        release(journey, true);
        assert_eq!(
            rect(journey, "zone-a"),
            target,
            "the drop reserves the right zone"
        );

        // Grabbed again, the tile follows the pointer delta, then drops left.
        let next = boxed(starts[0], top + GAP, starts[1] - GAP - 1, bottom - GAP);
        let (x, y) = (target[0] + 80, target[1] + 100);
        grab(journey, (x, y), true);
        key(journey, KEY_LEFTSHIFT);
        assert_eq!(
            rect(journey, "zone-a")[..2],
            target[..2],
            "the grab does not jump"
        );
        to(journey, (x - 48, y + 8));
        assert_eq!(
            rect(journey, "zone-a")[..2],
            [target[0] - 48, target[1] + 8],
            "the tile follows the pointer delta"
        );
        to(journey, (next[0] + next[2] - 32, y + 8));
        release(journey, true);
        assert_eq!(
            rect(journey, "zone-a"),
            next,
            "the second drop tiles into the left zone"
        );

        // A plain Super-drag floats it by the pointer delta; the keyboard nudges it.
        grab(journey, (next[0] + 80, next[1] + 100), true);
        to(journey, (next[0] + 144, next[1] + 100));
        release(journey, true);
        let moved = rect(journey, "zone-a");
        assert_eq!(
            moved[..2],
            [next[0] + 64, next[1]],
            "the plain drag moved the tile"
        );
        journey.key("Super+Shift+Right");
        journey.frames(1);
        let nudge = (right - left + 1) / 20;
        assert_eq!(
            rect(journey, "zone-a")[..2],
            [next[0] + 64 + nudge, next[1]],
            "Super+Shift+Right nudges the floating window by 5% of the output"
        );
    });
}

stilra_journey::catalog!(
    WINDOWS_TILING_SPLIT,
    WINDOWS_TILING_GAPS,
    WINDOWS_TILING_ZONES
);
