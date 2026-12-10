//! In-process compositor cases (tier 1): compositor and clients in this process, driven
//! through `wm::testing::Control`. Run under nextest, one process per case (the fixture
//! re-executes the case once to install its virtual clock page).

use std::time::Duration;
use wm::testing::{Control, Fixture, Input, Options};

const KEY_LEFTMETA: u32 = 125;
const KEY_T: u32 = 20;
const KEY_D: u32 = 32;
const BUTTON_LEFT: u32 = 272;
const FRAME: Duration = Duration::from_millis(9);
const BLUE: u32 = 0x20_60_c0;
const BLUE_RGB: [u8; 3] = [0x20, 0x60, 0xc0];
const RED: u32 = 0xc0_30_20;

fn center([x, y, w, h]: [i32; 4]) -> (usize, usize) {
    ((x + w / 2) as usize, (y + h / 2) as usize)
}

/// Protects docs/behavior window moves: Super + left drag moves a floating window by
/// the pointer delta, and the moved window is drawn at its new place.
#[test]
fn super_drag_moves_floating_window() {
    let mut wm = Fixture::new();
    let client = wm.add_client();
    wm.client(client).create_window("drag-me", BLUE);
    wm.advance(FRAME);

    let opened = wm.window("drag-me");
    assert_eq!(wm.focused(), Some(opened.id), "a new window takes focus");

    // Float it (Super+T) so the drag moves instead of re-tiling.
    wm.chord(&[KEY_LEFTMETA], KEY_T);
    wm.advance(FRAME);
    let floating = wm.window("drag-me");
    assert!(floating.floating, "Super+T floats the window: {floating:?}");

    let [left, top, width, height] = floating.rect.expect("laid out");
    let grab = (f64::from(left + width / 2), f64::from(top + height / 2));
    let delta = (-150, 90);
    wm.input(Input::PointerTo {
        x: grab.0,
        y: grab.1,
    });
    wm.advance(FRAME);
    wm.input(Input::Key {
        code: KEY_LEFTMETA,
        down: true,
    });
    wm.input(Input::Button {
        code: BUTTON_LEFT,
        down: true,
    });

    for tenth in 1..=10 {
        let progress = f64::from(tenth) / 10.0;
        wm.input(Input::PointerTo {
            x: grab.0 + f64::from(delta.0) * progress,
            y: grab.1 + f64::from(delta.1) * progress,
        });
        wm.advance(FRAME);
    }

    wm.input(Input::Button {
        code: BUTTON_LEFT,
        down: false,
    });
    wm.input(Input::Key {
        code: KEY_LEFTMETA,
        down: false,
    });
    wm.advance(FRAME);

    let moved = wm.window("drag-me");
    assert_eq!(
        moved.rect,
        Some([left + delta.0, top + delta.1, width, height]),
        "window moved by the pointer delta"
    );

    let frame = wm.frame();
    let probe = center(moved.content.expect("laid out"));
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

/// Protects docs/behavior focus: a newly opened window takes keyboard focus from the
/// focused one.
#[test]
fn focus_follows_new_window() {
    let mut wm = Fixture::new();
    let client = wm.add_client();
    wm.client(client).create_window("first", BLUE);
    wm.advance(FRAME);
    let first = wm.window("first");
    assert_eq!(wm.focused(), Some(first.id), "the first window takes focus");

    wm.client(client).create_window("second", RED);
    wm.advance(FRAME);
    let second = wm.window("second");
    assert_eq!(
        wm.focused(),
        Some(second.id),
        "focus moves to the new window"
    );
    assert_eq!(wm.windows().len(), 2, "both windows stay mapped");
}

/// Protects docs/behavior animations: an opening window zooms and fades in over the
/// configured duration; mid-way it is drawn smaller and translucent, after it is drawn
/// at its tile, opaque, and the frame is final.
#[test]
fn opening_animation_has_intermediate_and_final_frame() {
    let mut wm = Fixture::with_options(Options {
        config: "animations {\n enabled = yes\n open = linear 200ms\n}\n".into(),
        ..Options::default()
    });
    let client = wm.add_client();
    wm.client(client).create_window("opening", BLUE);
    wm.advance(FRAME);
    let opened = wm.window("opening");
    assert!(
        wm.animation().tracks.contains(&(opened.id, "open")),
        "opening starts the open animation: {:?}",
        wm.animation()
    );

    wm.advance(Duration::from_millis(100));
    let mid = wm.window("opening");
    let [x, y, w, h] = mid.rect.expect("laid out");
    let [dx, dy, dw, dh] = mid.drawn.expect("drawn");
    assert!(
        dw < w && dh < h && dx > x && dy > y,
        "mid-way the window is drawn inside its tile: {mid:?}"
    );
    assert!(
        (10..90).contains(&mid.opacity),
        "mid-way it is translucent: {mid:?}"
    );
    let state = wm.animation();
    assert!(
        state.running && !state.settled,
        "still animating: {state:?}"
    );
    let probe = center(mid.content.expect("laid out"));
    let blended = wm.frame().rgb(probe.0, probe.1);
    assert_ne!(blended, BLUE_RGB, "mid-way frame blends the window in");

    wm.advance(Duration::from_millis(120));
    let done = wm.window("opening");
    assert_eq!(
        done.drawn, done.rect,
        "drawn at its tile after the animation"
    );
    assert_eq!(done.opacity, 100, "opaque after the animation");
    let state = wm.animation();
    assert!(state.settled, "animation over, frame final: {state:?}");
    assert_eq!(
        wm.frame().rgb(probe.0, probe.1),
        BLUE_RGB,
        "final frame shows the window"
    );
}

/// Protects docs/behavior shortcuts: Super+D closes the focused window and only it.
#[test]
fn shortcut_closes_focused_window() {
    let mut wm = Fixture::new();
    let client = wm.add_client();
    wm.client(client).create_window("keep", RED);
    wm.advance(FRAME);
    let close = wm.client(client).create_window("close-me", BLUE);
    wm.advance(FRAME);
    let target = wm.window("close-me");
    assert_eq!(wm.focused(), Some(target.id), "the new window is focused");

    wm.chord(&[KEY_LEFTMETA], KEY_D);
    wm.advance(FRAME);
    assert!(
        wm.client(client).window(close).closed,
        "client asked to close"
    );
    let left: Vec<_> = wm.windows().into_iter().map(|w| w.app_id).collect();
    assert_eq!(
        left,
        [Some("keep".to_owned())],
        "only the focused window closed"
    );

    let keep = wm.window("keep");
    let probe = center(keep.content.expect("laid out"));
    assert_eq!(
        wm.frame().rgb(probe.0, probe.1),
        [0xc0, 0x30, 0x20],
        "the remaining window is drawn"
    );
}
