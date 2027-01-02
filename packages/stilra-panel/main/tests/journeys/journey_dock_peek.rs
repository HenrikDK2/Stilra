//! Hovering a dock preview of a covered window fades the windows above it and shows
//! it in place; moving to another card cross-fades; leaving restores everything;
//! clicking a card raises its window; an uncovered window changes nothing.

use stilra_journey::frame::{self, Frame, Rect};
use stilra_journey::panel::panel_control;
use stilra_journey::{BUTTON_LEFT, Control, Journey, Meta, Options, Pixels};

const DOCK_PEEK: Meta = Meta {
    name: "dock_peek",
    risk: "hovering a dock preview does not fade the windows covering it, snaps instead of \
           fading, flashes a cover back during a cross-fade, leaves a window faded or \
           lifted after the pointer left, or a click on a card jumps the stacking",
    doc: "docs/usage/panel.md#dock",
    paths: &[
        "packages/stilra-panel/main",
        "packages/stilra-wm/main/src/handlers/desktop/panel",
        "packages/stilra-wm/color-ops/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/shell-model/src",
        "packages/stilra-wm/proto-base/src",
        "packages/stilra-wm/lifecycle/src",
        "packages/stilra-wm/shell-proto/src",
        "packages/stilra-wm/window-ops/src/panel.rs",
    ],
    replaces: "python journey dock_peek.py (real foot windows replaced by test clients; \
                window geometry overlap replaced by per-window opacity and stacking state)",
    ..Meta::DEFAULT
};

const COLORS: [[u8; 3]; 4] = [[224, 56, 120], [67, 175, 96], [231, 141, 54], [52, 92, 214]];
const FADED: u8 = 8;
/// Popup grid of app `a`: right of the rail, level with its tile.
const GRID: Rect = [84, 0, 460, 214];
/// Dock tiles of apps `a` and `c`: cases see no installed apps, so nothing is pinned
/// and the running apps start below the workspace pills.
const TILE_A: (i32, i32) = (36, 102);
const TILE_C: (i32, i32) = (36, 198);
/// Where the pointer rests between steps, and the output area beside the dock and its
/// popup (above the resting pointer) that a finished peek must leave as it was.
const AWAY: (i32, i32) = (1100, 700);
const OUTSIDE: Rect = [560, 0, 720, 680];

fn pixel(frame: &Frame, (x, y): (i32, i32)) -> [u8; 3] {
    frame
        .pixels([x, y, 1, 1])
        .next()
        .expect("a pixel in the frame")
        .2
}

/// A point of window `a1` outside the rail and the popup grid, covered by another window
/// at rest: the peek must show `a1` there.
fn covered_point(journey: &Journey, a1: u32, rest: &Frame) -> (i32, i32) {
    let windows = journey.windows();
    let [x, y, w, h] = windows
        .iter()
        .find(|window| window.id == a1)
        .and_then(|window| window.content)
        .expect("a1 laid out");
    let inside = |(px, py): (i32, i32), [gx, gy, gw, gh]: Rect| {
        px >= gx && px < gx + gw && py >= gy && py < gy + gh
    };

    (0..8)
        .flat_map(|i| (0..8).map(move |j| (x + w * (2 * i + 1) / 16, y + h * (2 * j + 1) / 16)))
        .find(|&point| {
            point.0 > GRID[0]
                && !inside(point, GRID)
                && frame::distance(pixel(rest, point), COLORS[0]) > 60
        })
        .expect("a covered point of a1 beside the popup")
}

/// After a finished step the area beside the dock shows exactly the rest frame.
fn outside_unchanged(journey: &mut Journey, rest: &Frame, what: &str) {
    journey.until("the animations to end", |j| j.animation().settled);
    let now = journey.frame();
    let difference = frame::max_difference(rest, &now, OUTSIDE);
    assert!(
        difference <= 2,
        "{what}: the desktop beside the dock changed by {difference}"
    );
}

/// Opacity in percent of the windows `[a1, a2, b, c]`.
fn opacities(journey: &Journey, ids: &[u32; 4]) -> [u8; 4] {
    let windows = journey.windows();

    ids.map(|id| {
        windows
            .iter()
            .find(|w| w.id == id)
            .expect("a mapped window")
            .opacity
    })
}

/// Samples the opacities every frame after `trigger` until `done` holds.
fn trace(
    journey: &mut Journey,
    ids: &[u32; 4],
    what: &str,
    trigger: impl FnOnce(&mut Journey),
    done: impl Fn([u8; 4]) -> bool,
) -> Vec<[u8; 4]> {
    let mut seen = Vec::new();
    trigger(journey);
    journey.until(what, |j| {
        seen.push(opacities(j, ids));
        done(*seen.last().expect("a sample"))
    });

    seen
}

fn stacking(journey: &Journey) -> Vec<u32> {
    journey.windows().iter().map(|w| w.id).collect()
}

/// Card centres of the popup of the app at `tile`, once it is drawn. The cards sit
/// side by side in window order, level with the tile; thumbnails are not
/// needed to hover them (the harness compositor never feeds the preview streams).
fn open_popup(
    journey: &mut Journey,
    rest: &Frame,
    tile: (i32, i32),
    cards: usize,
) -> Vec<(i32, i32)> {
    // An earlier popup closes on its own once left: opening must not mistake it for this one.
    let before = journey.until_frame("the earlier popup to close", |f| {
        stilra_journey::frame::max_difference(f, rest, GRID) <= 2
    });
    journey.pointer_to(tile.0, tile.1);
    journey.until_frame("the preview popup", |f| {
        stilra_journey::frame::max_difference(f, &before, GRID) > 30
    });

    (0..cards as i32)
        .map(|i| (190 + 226 * i, tile.1 + 7))
        .collect()
}

#[test]
fn dock_peek() {
    let options = Options {
        config: format!(
            "\napp journey-peek-* {{\n floating = yes\n}}{}",
            panel_control()
        ),
        animations: true,
        ..Options::default()
    };

    stilra_journey::run(&DOCK_PEEK, options, |journey: &mut Journey| {
        let panel = journey.launch(env!("CARGO_BIN_EXE_stilra-panel"), &[]);
        journey.until("the dock", |j| j.layer("panel").is_some());
        let client = journey.add_client();

        for (app, color) in [("a", 0), ("a", 1), ("b", 2), ("c", 3)] {
            let [r, g, b] = COLORS[color];
            let rgb = u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b);
            journey
                .client(client)
                .create_window(&format!("journey-peek-{app}"), rgb);
            journey.until("the window to map", |j| j.windows().len() == color + 1);
        }

        let ids: [u32; 4] = std::array::from_fn(|i| stacking(journey)[i]);
        journey.until("the animations to end", |j| j.animation().settled);
        let rest = opacities(journey, &ids);
        assert_eq!(rest, [100; 4], "no window starts faded");
        let order = stacking(journey);
        journey.pointer_to(AWAY.0, AWAY.1);
        journey.until("the animations to end", |j| j.animation().settled);
        let rest_frame = journey.frame();
        let point = covered_point(journey, ids[0], &rest_frame);

        // Peek the covered window from its preview.
        let cards = open_popup(journey, &rest_frame, TILE_A, 2);
        let samples = trace(
            journey,
            &ids,
            "the covers to fade",
            |j| j.pointer_to(cards[0].0, cards[0].1),
            |s| s[3] <= FADED && s[2] <= FADED && s[1] <= FADED,
        );
        assert!(
            samples.iter().all(|s| s[0] == 100),
            "the peeked window stays opaque"
        );
        assert!(
            samples.windows(2).all(|w| w[1][3] <= w[0][3]),
            "the cover fades monotonically: {samples:?}"
        );
        assert!(
            samples.iter().any(|s| s[3] > FADED && s[3] < 100),
            "the cover fades through steps instead of snapping: {samples:?}"
        );
        assert_eq!(stacking(journey), order, "peeking does not restack");
        journey.until("the peek to settle", |j| j.animation().settled);
        let shown = pixel(&journey.frame(), point);
        assert!(
            frame::distance(shown, COLORS[0]) <= 24,
            "the peeked window shows through its faded covers at {point:?}: {shown:?}"
        );

        // The next card cross-fades without a cover flashing back.
        let samples = trace(
            journey,
            &ids,
            "the second card's peek",
            |j| j.pointer_to(cards[1].0, cards[1].1),
            |s| s[1] == 100 && s[2] <= FADED && s[3] <= FADED,
        );
        assert!(
            samples.iter().all(|s| s[2] < 90 && s[3] < 90),
            "a cover flashed back during the cross-fade: {samples:?}"
        );

        // Leaving restores every window.
        trace(
            journey,
            &ids,
            "the peek to end",
            |j| j.pointer_to(AWAY.0, AWAY.1),
            |s| s == rest,
        );
        outside_unchanged(journey, &rest_frame, "leaving the popup");
        assert_eq!(stacking(journey), order, "leaving restores the stacking");

        // An uncovered window: nothing fades.
        let cards = open_popup(journey, &rest_frame, TILE_C, 1);
        journey.pointer_to(cards[0].0, cards[0].1);
        journey.frames(30);
        assert_eq!(
            opacities(journey, &ids),
            rest,
            "hovering the top window fades nothing"
        );
        journey.pointer_to(AWAY.0, AWAY.1);
        journey.until("the popup to close", |j| j.animation().settled);
        outside_unchanged(journey, &rest_frame, "hovering the top window");

        sweep(journey, &rest_frame, &ids, rest, &order);
        outside_unchanged(journey, &rest_frame, "the fast sweep");
        click_raises(journey, &rest_frame, &ids, rest);
        assert!(
            journey.app(panel).exited().is_none(),
            "the panel keeps running"
        );
    });
}

/// A fast sweep over the cards leaves nothing faded.
fn sweep(journey: &mut Journey, rest_frame: &Frame, ids: &[u32; 4], rest: [u8; 4], order: &[u32]) {
    let cards = open_popup(journey, rest_frame, TILE_A, 2);
    journey.pointer_to(cards[0].0, cards[0].1);
    journey.frames(1);
    journey.pointer_to(cards[1].0, cards[1].1);
    journey.frames(1);
    journey.pointer_to(AWAY.0, AWAY.1);
    trace(
        journey,
        ids,
        "the sweep to leave nothing",
        |_| {},
        |s| s == rest,
    );
    assert_eq!(stacking(journey), order, "the sweep restacked nothing");
}

/// Clicking a card raises its window without a jump.
fn click_raises(journey: &mut Journey, rest_frame: &Frame, ids: &[u32; 4], rest: [u8; 4]) {
    let cards = open_popup(journey, rest_frame, TILE_A, 2);
    journey.pointer_to(cards[0].0, cards[0].1);
    journey.until("the peek", |j| opacities(j, ids)[3] <= FADED);
    let samples = trace(
        journey,
        ids,
        "the raised window to settle",
        |j| {
            j.button(BUTTON_LEFT, true);
            j.button(BUTTON_LEFT, false);
        },
        |s| s == rest,
    );
    assert!(
        samples.iter().all(|s| s[0] == 100),
        "the raised window flashed: {samples:?}"
    );
    assert!(
        samples.windows(2).all(|w| w[1][3] >= w[0][3]),
        "the cover returns monotonically after the click: {samples:?}"
    );
    assert_eq!(
        stacking(journey).last(),
        Some(&ids[0]),
        "the clicked card's window is on top"
    );
}

stilra_journey::catalog!(DOCK_PEEK);
