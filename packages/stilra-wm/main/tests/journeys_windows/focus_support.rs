//! Shared steps and pixel probes of the cases in `journey_windows_focus.rs`.

use std::time::Duration;
use stilra_journey::{Control, Journey, Pixels, frame};

pub(super) const RED: u32 = 0xad352b;
pub(super) const BLUE: u32 = 0x295caa;

pub(super) fn open(
    journey: &mut Journey,
    client: stilra_journey::testing::ClientId,
    app_id: &str,
    color: u32,
) {
    let count = journey.windows().len();
    journey.client(client).create_window(app_id, color);
    journey.until(&format!("{app_id} to map"), |journey| {
        journey.windows().len() > count && journey.window(app_id).rect.is_some()
    });
    journey.frames(1);
}

pub(super) fn rect(journey: &Journey, app_id: &str) -> [i32; 4] {
    journey.window(app_id).rect.expect("laid out")
}

pub(super) fn focused(journey: &Journey) -> String {
    let id = journey.focused().expect("a focused window");
    journey
        .windows()
        .into_iter()
        .find(|window| window.id == id)
        .and_then(|window| window.app_id)
        .unwrap_or_default()
}

pub(super) fn center([x, y, w, h]: [i32; 4]) -> (i32, i32) {
    (x + w / 2, y + h / 2)
}

/// After `step`, `app_id` has the focus and `points` show `colors`.
pub(super) fn check(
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
pub(super) const DWELL: Duration = Duration::from_millis(28);

/// The active outline colour, used by nothing else on screen.
pub(super) const MARK: u32 = 0xfd13b7;

/// The 2 px border strokes of window `app_id`, 16 px short of the rounded corners.
pub(super) fn strokes(journey: &Journey, app_id: &str) -> [[i32; 4]; 4] {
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
pub(super) fn rims(journey: &mut Journey, step: &str, focused: &str, other: &str) {
    let (lit, unlit) = (strokes(journey, focused), strokes(journey, other));
    let mark = frame::rgb(MARK);
    journey.until(&format!("{step}: the outline on {focused} only"), |j| {
        let shot = j.frame();
        lit.iter().all(|&side| shot.uniform(side, mark, 0))
            && unlit.iter().all(|&side| shot.count(side, mark, 0) == 0)
    });
}
