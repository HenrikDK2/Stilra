//! Shared steps and pixel probes of the cases in `journey_windows_tiling.rs`.

use stilra_journey::{Control, Frame, Journey, KEY_LEFTMETA, frame};

pub(super) const KEY_LEFTSHIFT: u32 = 42;
pub(super) const GAP: i32 = 11;

/// Python's inclusive `(left, top, right, bottom)` box as a `[x, y, w, h]` rect.
pub(super) fn boxed(left: i32, top: i32, right: i32, bottom: i32) -> [i32; 4] {
    [left, top, right - left + 1, bottom - top + 1]
}

pub(super) fn open(
    journey: &mut Journey,
    client: stilra_journey::testing::ClientId,
    app_id: &str,
) -> [i32; 4] {
    let count = journey.windows().len();
    journey.client(client).create_window(app_id, 0x20_60_c0);
    journey.until(&format!("{app_id} to tile"), |journey| {
        journey.windows().len() > count && journey.window(app_id).rect.is_some()
    });
    journey.frames(1);

    rect(journey, app_id)
}

pub(super) fn rect(journey: &Journey, app_id: &str) -> [i32; 4] {
    journey.window(app_id).rect.expect("laid out")
}

pub(super) fn to(journey: &mut Journey, (x, y): (i32, i32)) {
    journey.pointer_to(x, y);
    journey.frames(1);
}

pub(super) fn key(journey: &mut Journey, code: u32) {
    for down in [true, false] {
        journey.send_key(code, down);
    }

    journey.frames(1);
}

/// Presses the left button at `at`, with Super held when `modifier`.
pub(super) fn grab(journey: &mut Journey, at: (i32, i32), modifier: bool) {
    if modifier {
        journey.send_key(KEY_LEFTMETA, true);
    }

    to(journey, at);
    journey.button(stilra_journey::BUTTON_LEFT, true);
    journey.frames(1);
}

pub(super) fn release(journey: &mut Journey, modifier: bool) {
    journey.button(stilra_journey::BUTTON_LEFT, false);

    if modifier {
        journey.send_key(KEY_LEFTMETA, false);
    }

    journey.until("the drop to settle", |journey| journey.animation().settled);
}

/// The preview rim covers `target`'s edges and leaves `outside` untouched.
pub(super) fn preview(
    shot: &Frame,
    before: &Frame,
    target: [i32; 4],
    outside: &[(i32, i32)],
) -> bool {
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
