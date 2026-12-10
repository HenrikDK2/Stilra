//! In-process compositor cases (tier 1): compositor and clients in this process, driven
//! through `wm::testing::Control`. Run under nextest, one process per case (the fixture
//! re-executes the case once to install its virtual clock page).

use std::time::Duration;
use wm::testing::{Control, Fixture, Options};

const FRAME: Duration = Duration::from_millis(9);
const BLUE: u32 = 0x20_60_c0;
const BLUE_RGB: [u8; 3] = [0x20, 0x60, 0xc0];

fn center([x, y, w, h]: [i32; 4]) -> (usize, usize) {
    ((x + w / 2) as usize, (y + h / 2) as usize)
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
