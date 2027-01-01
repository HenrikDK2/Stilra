//! Focus moves between windows by key, pointer and Alt+Tab without changing what they
//! draw, raises the window it lands on, and close acts on the focused window only. With
//! `focus-indicator = always`, only the focused tile wears the active outline.

use std::time::Duration;
use stilra_journey::{Control, Journey, Meta, Options, Pixels, frame};

const WINDOWS_FOCUS_PIXELS: Meta = Meta {
    name: "windows_focus_pixels",
    risk: "a focus change repaints a window's content, the always-on active outline misses a \
           side of the focused tile or stays on the unfocused one, hovering an exposed side of an \
           overlapped floating window does not raise it, Alt+Tab does not cycle the \
           floating windows, or Super+d closes the wrong one",
    doc: "docs/usage/desktop.md#floating",
    paths: &[
        "packages/stilra-wm/main/src/state",
        "packages/stilra-wm/main/src/input",
        "packages/stilra-wm/input/src",
        "packages/stilra-wm/main/src/render",
    ],
    replaces: "python journey window_focus.py focus_pixels, its OUTLINE/DIVIDER border checks \
               included (case windows; coloured foot terminals replaced by in-process test \
               clients)",
    ..Meta::DEFAULT
};

const WINDOWS_FOCUS_DIRECTIONS: Meta = Meta {
    name: "windows_focus_directions",
    risk: "Super+arrows move keyboard focus to the wrong tile, Super+Shift+Right does not \
           swap the master into the stack, layout next/prev does not move and restore the \
           tiles, or Super+d closes another window than the focused one",
    doc: "docs/usage/shortcuts.md#keybindings",
    paths: &[
        "packages/stilra-wm/core/src",
        "packages/stilra-wm/desktop-model/src",
        "packages/stilra-wm/core/api/src",
        "packages/stilra-wm/settings/src",
        "packages/stilra-wm/main/src/input",
        "packages/stilra-wm/input/src",
    ],
    replaces: "python journey window_focus.py keyboard_focus step 'move keyboard focus \
               left, right, up and down between real windows' (case windows; GTK4 and Qt6 \
               clients replaced by in-process test clients, their float/retile stays tier 2)",
    ..Meta::DEFAULT
};

const RED: u32 = 0xad352b;
const BLUE: u32 = 0x295caa;

fn open(journey: &mut Journey, client: wm::testing::ClientId, app_id: &str, color: u32) {
    let count = journey.windows().len();
    journey.client(client).create_window(app_id, color);
    journey.until(&format!("{app_id} to map"), |journey| {
        journey.windows().len() > count && journey.window(app_id).rect.is_some()
    });
    journey.frames(1);
}

fn rect(journey: &Journey, app_id: &str) -> [i32; 4] {
    journey.window(app_id).rect.expect("laid out")
}

fn focused(journey: &Journey) -> String {
    let id = journey.focused().expect("a focused window");
    journey
        .windows()
        .into_iter()
        .find(|window| window.id == id)
        .and_then(|window| window.app_id)
        .unwrap_or_default()
}

fn center([x, y, w, h]: [i32; 4]) -> (i32, i32) {
    (x + w / 2, y + h / 2)
}

/// After `step`, `app_id` has the focus and `points` show `colors`.
fn check(
    journey: &mut Journey,
    step: &str,
    app_id: &str,
    points: &[(i32, i32)],
    colors: &[[u8; 3]],
) {
    journey.frames(1);
    assert_eq!(focused(journey), app_id, "{step}: focus");
    let shot = journey.frame();
    let seen: Vec<_> = points
        .iter()
        .map(|&(x, y)| shot.rgb(x as usize, y as usize))
        .collect();
    assert_eq!(seen, colors, "{step}: pixels at {points:?}");
}

/// How long the pointer rests in a window before hover focuses it
/// (docs/usage/desktop.md#focus-indicator).
const DWELL: Duration = Duration::from_millis(28);

/// The active outline colour, used by nothing else on screen.
const MARK: u32 = 0xfd13b7;

/// The 2 px border strokes of window `app_id`, 16 px short of the rounded corners.
fn strokes(journey: &Journey, app_id: &str) -> [[i32; 4]; 4] {
    let [x, y, w, h] = rect(journey, app_id);

    [
        [x + 16, y, w - 32, 2],
        [x + 16, y + h - 2, w - 32, 2],
        [x, y + 16, 2, h - 32],
        [x + w - 2, y + 16, 2, h - 32],
    ]
}

/// After `step`, every side of `focused`'s border is the active outline and no pixel of
/// `other`'s border is.
fn rims(journey: &mut Journey, step: &str, focused: &str, other: &str) {
    let (lit, unlit) = (strokes(journey, focused), strokes(journey, other));
    let mark = frame::rgb(MARK);
    journey.until(&format!("{step}: the outline on {focused} only"), |j| {
        let shot = j.frame();
        lit.iter().all(|&side| shot.uniform(side, mark, 0))
            && unlit.iter().all(|&side| shot.count(side, mark, 0) == 0)
    });
}

#[test]
fn windows_focus_pixels() {
    // The bench setting of Python's windows case: the focused window keeps its outline.
    let options = Options {
        config: "theme {\n outline-active = #fd13b7\n}\nfocus-indicator = always\n\
                 focus-indicator-style = outline\n"
            .into(),
        ..Options::default()
    };

    stilra_journey::run(&WINDOWS_FOCUS_PIXELS, options, |journey| {
        journey.frames(1);
        let empty = journey.frame();
        let client = journey.add_client();
        open(journey, client, "focus-red", RED);
        open(journey, client, "focus-blue", BLUE);
        let (red, blue) = (frame::rgb(RED), frame::rgb(BLUE));

        // The newest window takes the left master tile and the focus.
        let points = [
            center(rect(journey, "focus-red")),
            center(rect(journey, "focus-blue")),
        ];
        check(journey, "opening", "focus-blue", &points, &[red, blue]);
        rims(journey, "opening", "focus-blue", "focus-red");
        journey.key("Super+Right");
        check(journey, "Super+Right", "focus-red", &points, &[red, blue]);
        rims(journey, "Super+Right", "focus-red", "focus-blue");
        journey.key("Super+Left");
        check(journey, "Super+Left", "focus-blue", &points, &[red, blue]);
        rims(journey, "Super+Left", "focus-blue", "focus-red");
        journey.key("Super+Right");
        check(
            journey,
            "Super+Right again",
            "focus-red",
            &points,
            &[red, blue],
        );

        let points = float_both(journey);
        let [red_side, _, blue_side] = points;
        check(
            journey,
            "the moved float",
            "focus-blue",
            &points,
            &[red, blue, blue],
        );

        journey.pointer_to(red_side.0, red_side.1);
        journey.advance(DWELL);
        check(
            journey,
            "hovering red's side",
            "focus-red",
            &points,
            &[red, red, blue],
        );
        journey.pointer_to(blue_side.0, blue_side.1);
        journey.advance(DWELL);
        check(
            journey,
            "hovering blue's side",
            "focus-blue",
            &points,
            &[red, blue, blue],
        );

        journey.key("Alt+Tab");
        check(journey, "Alt+Tab", "focus-red", &points, &[red, red, blue]);
        journey.key("Alt+Tab");
        check(
            journey,
            "Alt+Tab again",
            "focus-blue",
            &points,
            &[red, blue, blue],
        );
        journey.key("Super+d");
        journey.until("blue to close", |journey| journey.windows().len() == 1);
        let back = empty.rgb(blue_side.0 as usize, blue_side.1 as usize);
        check(journey, "Super+d", "focus-red", &points, &[red, red, back]);
    });
}

#[test]
fn windows_focus_directions() {
    stilra_journey::run(&WINDOWS_FOCUS_DIRECTIONS, Options::default(), |journey| {
        let client = journey.add_client();

        for (app_id, color) in [("dir-a", 0x30_40_50), ("dir-b", 0x40_50_30), ("dir-c", RED)] {
            open(journey, client, app_id, color);
        }

        let master = rect(journey, "dir-c");
        assert_eq!(focused(journey), "dir-c", "the newest window has the focus");
        journey.key("Super+Right");
        journey.frames(1);
        let upper_id = focused(journey);
        let upper = rect(journey, &upper_id);
        assert!(
            upper[0] > master[0],
            "Super+Right focuses the stack: {upper:?}"
        );
        let vertical = if upper[1] == master[1] { "Down" } else { "Up" };
        journey.key(&format!("Super+{vertical}"));
        journey.frames(1);
        let lower_id = focused(journey);
        let lower = rect(journey, &lower_id);
        assert!(
            lower_id != upper_id && lower[0] == upper[0],
            "Super+{vertical} focuses the other stack tile"
        );
        journey.key(if vertical == "Down" {
            "Super+Up"
        } else {
            "Super+Down"
        });
        journey.frames(1);
        assert_eq!(
            focused(journey),
            upper_id,
            "the reverse key restores the focus"
        );
        journey.key("Super+Left");
        journey.frames(1);
        assert_eq!(focused(journey), "dir-c", "Super+Left focuses the master");

        journey.key("Super+Shift+Right");
        journey.frames(1);
        let tiles = [master, upper, lower];
        let swapped = rect(journey, "dir-c");
        assert!(
            swapped == upper || swapped == lower,
            "Super+Shift+Right moves the focused master into the stack: {swapped:?}"
        );
        journey.key("Super+Tab");
        journey.until("the next layout", |j| j.animation().settled);
        let next = rect(journey, "dir-c");
        assert!(
            !tiles.contains(&next),
            "layout next moves the tile: {next:?}"
        );
        journey.key("Super+Shift+Tab");
        journey.until("the previous layout", |j| j.animation().settled);
        let back = rect(journey, "dir-c");
        assert!(
            tiles[1..].contains(&back),
            "layout prev restores master-stack: {back:?}"
        );

        journey.key("Super+d");
        journey.until("the focused window to close", |j| j.windows().len() == 2);
        let left: Vec<_> = journey
            .windows()
            .into_iter()
            .filter_map(|w| w.app_id)
            .collect();
        assert!(
            !left.contains(&"dir-c".into()),
            "Super+d closed the focused window: {left:?}"
        );
    });
}

/// Floats both windows, moves blue right of red, and returns points on red's exposed
/// side, the overlap and blue's exposed side.
fn float_both(journey: &mut Journey) -> [(i32, i32); 3] {
    journey.key("Super+t");
    journey.frames(1);
    let red_float = rect(journey, "focus-red");
    journey.key("Alt+Tab");
    journey.frames(1);
    assert_eq!(
        focused(journey),
        "focus-blue",
        "Alt+Tab focuses the tiled window"
    );
    journey.key("Super+t");
    journey.frames(1);
    let centered = rect(journey, "focus-blue");
    assert_eq!(centered[2], red_float[2], "both float at the same size");
    journey.key("Super+Shift+Right");
    journey.frames(1);
    let blue_float = rect(journey, "focus-blue");
    assert!(
        blue_float[0] > centered[0],
        "Super+Shift+Right moves the float right"
    );

    let y = red_float[1] + red_float[3] / 2;
    let red_side = (red_float[0] + 20, y);
    let blue_side = (blue_float[0] + blue_float[2] - 20, y);
    let overlap = ((blue_float[0] + red_float[0] + red_float[2]) / 2, y);
    assert!(
        red_side.0 < blue_float[0] + 2
            && blue_float[0] + 2 < overlap.0
            && overlap.0 < red_float[0] + red_float[2] - 2
            && red_float[0] + red_float[2] - 2 < blue_side.0,
        "the floats overlap in the middle: {red_float:?} {blue_float:?}"
    );

    [red_side, overlap, blue_side]
}

stilra_journey::catalog!(WINDOWS_FOCUS_PIXELS, WINDOWS_FOCUS_DIRECTIONS);
