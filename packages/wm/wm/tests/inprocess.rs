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
    let mut fixture = Fixture::new();
    let client = fixture.add_client();
    fixture.client(client).create_window("drag-me", BLUE);
    fixture.step(FRAME);
    fixture.step(FRAME);

    let opened = fixture.window("drag-me");
    assert_eq!(
        fixture.focused(),
        Some(opened.id),
        "a new window takes focus"
    );

    // Float it (Super+T) so the drag moves instead of re-tiling.
    let mut time = 1_000;
    fixture.key(time, KEY_LEFTMETA, true);
    fixture.key(time + 1, KEY_T, true);
    fixture.key(time + 2, KEY_T, false);
    fixture.step(FRAME);
    fixture.step(FRAME);
    let floating = fixture.window("drag-me");
    assert!(floating.floating, "Super+T floats the window: {floating:?}");

    let [left, top, width, height] = floating.rect;
    let grab = (f64::from(left + width / 2), f64::from(top + height / 2));
    let delta = (-150, 90);
    time += 10;
    fixture.pointer_to(time, grab);
    fixture.step(FRAME);
    fixture.button(time + 1, BUTTON_LEFT, true);

    for tenth in 1..=10 {
        time += 8;
        let progress = f64::from(tenth) / 10.0;
        fixture.pointer_to(
            time,
            (
                grab.0 + f64::from(delta.0) * progress,
                grab.1 + f64::from(delta.1) * progress,
            ),
        );
        fixture.step(FRAME);
    }

    fixture.button(time + 1, BUTTON_LEFT, false);
    fixture.key(time + 2, KEY_LEFTMETA, false);
    fixture.step(FRAME);
    fixture.step(FRAME);

    let moved = fixture.window("drag-me");
    assert_eq!(
        moved.rect,
        [left + delta.0, top + delta.1, width, height],
        "window moved by the pointer delta"
    );

    let frame = fixture.frame();
    let [content_left, content_top, content_width, content_height] = moved.content;
    let probe = (
        (content_left + content_width / 2) as usize,
        (content_top + content_height / 2) as usize,
    );
    assert_eq!(
        frame.rgb(probe.0, probe.1),
        BLUE_RGB,
        "window drawn at its new place"
    );
    // The strip the window left (old top-right corner) was repainted.
    let vacated = ((left + width - 20) as usize, (top + 20) as usize);
    assert_ne!(
        frame.rgb(vacated.0, vacated.1),
        BLUE_RGB,
        "vacated area repainted"
    );
}
