//! In-process compositor cases (tier 1): compositor and clients in this process.
//! Run under nextest, one process per case (the fixture re-executes the case once
//! to install its virtual clock page).

use std::time::Duration;
use wm::testing::Fixture;

const KEY_LEFTMETA: u32 = 125;
const KEY_T: u32 = 20;
const BUTTON_LEFT: u32 = 272;
const FRAME: Duration = Duration::from_millis(9);
const BLUE: u32 = 0x20_60_c0;
const BLUE_RGB: [u8; 3] = [0x20, 0x60, 0xc0];

/// Protects docs/behavior window moves: Super + left drag moves a floating window by
/// the pointer delta, and the moved window is drawn at its new place.
#[test]
fn super_drag_moves_floating_window() {
    let mut f = Fixture::new();
    let client = f.add_client();
    f.client(client).create_window("drag-me", BLUE);
    f.step(FRAME);
    f.step(FRAME);

    let opened = f.window("drag-me");
    assert_eq!(f.focused(), Some(opened.id), "a new window takes focus");

    // Float it (Super+T) so the drag moves instead of re-tiling.
    let mut time = 1_000;
    f.key(time, KEY_LEFTMETA, true);
    f.key(time + 1, KEY_T, true);
    f.key(time + 2, KEY_T, false);
    f.step(FRAME);
    f.step(FRAME);
    let floating = f.window("drag-me");
    assert!(floating.floating, "Super+T floats the window: {floating:?}");

    let [x, y, w, h] = floating.rect;
    let grab = (f64::from(x + w / 2), f64::from(y + h / 2));
    let delta = (-150, 90);
    time += 10;
    f.pointer_to(time, grab);
    f.step(FRAME);
    f.button(time + 1, BUTTON_LEFT, true);

    for i in 1..=10 {
        time += 8;
        let t = f64::from(i) / 10.0;
        f.pointer_to(
            time,
            (
                grab.0 + f64::from(delta.0) * t,
                grab.1 + f64::from(delta.1) * t,
            ),
        );
        f.step(FRAME);
    }

    f.button(time + 1, BUTTON_LEFT, false);
    f.key(time + 2, KEY_LEFTMETA, false);
    f.step(FRAME);
    f.step(FRAME);

    let moved = f.window("drag-me");
    assert_eq!(
        moved.rect,
        [x + delta.0, y + delta.1, w, h],
        "window moved by the pointer delta"
    );

    let frame = f.frame();
    let [cx, cy, cw, ch] = moved.content;
    let probe = ((cx + cw / 2) as usize, (cy + ch / 2) as usize);
    assert_eq!(
        frame.rgb(probe.0, probe.1),
        BLUE_RGB,
        "window drawn at its new place"
    );
    // The strip the window left (old top-right corner) was repainted.
    let vacated = ((x + w - 20) as usize, (y + 20) as usize);
    assert_ne!(
        frame.rgb(vacated.0, vacated.1),
        BLUE_RGB,
        "vacated area repainted"
    );
}
