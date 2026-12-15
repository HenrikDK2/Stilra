//! The standalone viewer follows the size the window manager gives it.

use stilra_journey::{Clock, Control, Input, Journey, KEY_LEFTMETA, Meta, Options, files_a};

const RESIZE: Meta = Meta {
    name: "image_viewer_resize",
    risk: "the standalone image viewer pins its window to one size, so Super-right-drag resizing \
           or retiling leaves it unchanged or its card unpainted",
    doc: "docs/usage/apps.md#image-viewer",
    paths: &[
        "packages/image-viewer/image-viewer",
        "libs/facade/app/src/overlay",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "",
};

const APP_ID: &str = "image-viewer";
const BUTTON_RIGHT: u32 = 273;

fn content(journey: &Journey) -> [i32; 4] {
    journey.window(APP_ID).content.expect("window content")
}

/// Holds Super and drags the right button from `from` to `to`.
fn resize(journey: &mut Journey, from: (i32, i32), to: (i32, i32)) {
    let point = |(x, y): (i32, i32)| Input::PointerTo {
        x: f64::from(x),
        y: f64::from(y),
    };

    journey.send_key(KEY_LEFTMETA, true);
    journey.input(point(from));
    journey.input(Input::Button {
        code: BUTTON_RIGHT,
        down: true,
    });
    journey.input(point(to));
    journey.frames(2);
    journey.input(Input::Button {
        code: BUTTON_RIGHT,
        down: false,
    });
    journey.send_key(KEY_LEFTMETA, false);
    journey.frames(1);
}

/// Drags the bottom-right corner of `window` by `by`, then waits until the viewer
/// paints its card up to the new bottom-right edge.
fn resized(journey: &mut Journey, window: [i32; 4], by: (i32, i32)) -> [i32; 4] {
    let [x, y, width, height] = window;
    let corner = (x + width - 20, y + height - 20);
    resize(journey, corner, (corner.0 + by.0, corner.1 + by.1));
    journey.until("the viewer to take the new size", |j| content(j) != window);
    journey.frames(4);
    let now = content(journey);
    journey.until("the card to fill the resized window", |j| {
        let frame = j.frame();
        let [x, y, width, height] = content(j);
        let card = files_a::pixel(&frame, x + 4, y + height / 2);

        files_a::pixel(&frame, x + width - 6, y + height / 2 + 100) == card
            && files_a::pixel(&frame, x + width / 2, y + height - 6) == card
    });

    now
}

#[test]
fn image_viewer_resize() {
    stilra_journey::run(&RESIZE, Options::default(), |journey: &mut Journey| {
        let picture = journey.home().join("one.png");
        std::fs::write(&picture, files_a::png([231, 103, 27])).expect("fixture image");
        journey.launch(env!("CARGO_BIN_EXE_image-viewer"), &["one.png"]);
        journey.until("the viewer to map", |j| {
            j.windows()
                .iter()
                .any(|w| w.app_id.as_deref() == Some(APP_ID) && w.content.is_some())
        });

        if !journey.window(APP_ID).floating {
            journey.key("Super+t");
            journey.frames(2);
        }

        let start = content(journey);
        let shrunk = resized(journey, start, (-300, -200));
        assert!(
            shrunk[2] <= start[2] - 250 && shrunk[3] <= start[3] - 150,
            "Super-right-drag shrank {start:?} to {shrunk:?}"
        );
        let grown = resized(journey, shrunk, (120, 80));
        assert!(
            grown[2] >= shrunk[2] + 100 && grown[3] >= shrunk[3] + 60,
            "Super-right-drag grew {shrunk:?} to {grown:?}"
        );
    });
}

stilra_journey::catalog!(RESIZE);
