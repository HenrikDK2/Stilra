//! The standalone viewer zooms by key, indicator and Ctrl+wheel, and pans by dragging.

use stilra_journey::{Clock, Control, Frame, Input, Journey, Meta, Options, files_a, files_b};

const ZOOM: Meta = Meta {
    name: "image_viewer_zoom",
    risk: "the standalone image viewer ignores zoom keys, the percentage indicator, Ctrl+wheel \
           or dragging, or zooms about the wrong point, or enlarges a picture to fit",
    doc: "docs/usage/apps.md#image-viewer",
    paths: &[
        "packages/image-viewer/image-viewer",
        "libs/toolkit/ui/src/widgets/image_view",
        "libs/toolkit/raster",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "",
};

const APP_ID: &str = "image-viewer";
const LEFT_CTRL: u32 = 29;
const RED: [u8; 3] = [200, 30, 30];
const BLUE: [u8; 3] = [30, 60, 200];
const SIDE: (usize, usize) = (2400, 1500);

fn content(journey: &Journey) -> [i32; 4] {
    journey.window(APP_ID).content.expect("window content")
}

/// Stage size: the card is the window, with a 52 px header and a 12 px margin.
fn stage(journey: &Journey) -> (i32, i32) {
    let [_, _, width, height] = content(journey);

    (width - 24, height - 64)
}

/// Width of the red half on the stage's middle row.
fn red(journey: &mut Journey) -> i32 {
    let [_, y, _, height] = content(journey);
    let frame = journey.frame();

    files_a::span(&frame, y + 52 + (height - 64) / 2, RED).map_or(0, |(from, to)| to - from)
}

fn until_red(journey: &mut Journey, what: &str, expected: i32) {
    journey.until(what, |j| (red(j) - expected).abs() <= 3);
}

/// Waits until the indicator is tinted and three frames in a row paint the same stage
/// pixels that differ from `unlike`, so the glide to a new zoom has ended. Returns them.
fn settled(
    journey: &mut Journey,
    (x, y, width): (i32, i32, i32),
    indicator: (i32, i32),
    unlike: &[[u8; 3]],
) -> Vec<[u8; 3]> {
    let mut last = Vec::new();
    let mut same = 0;
    journey.until_frame("the picture to settle", |frame: &Frame| {
        let now: Vec<_> = (1..8)
            .map(|i| files_a::pixel(frame, x + width * i / 8, y + 300))
            .collect();
        same = if now == last { same + 1 } else { 0 };
        let fresh = now != unlike;
        last = now;
        let tinted = files_a::pixel(frame, indicator.0 - 30, indicator.1)
            != files_a::pixel(frame, x - 8, indicator.1);
        same >= 3 && tinted && fresh
    });

    last
}

#[test]
fn image_viewer_zoom() {
    stilra_journey::run(&ZOOM, Options::default(), |journey: &mut Journey| {
        let home = journey.home();
        let halves = files_b::halves_png(SIDE.0, SIDE.1, 0xc81e1e, 0x1e3cc8);
        std::fs::write(home.join("a-halves.png"), halves).expect("fixture image");
        std::fs::write(home.join("b-dusk.png"), files_b::landscape_png(1600, 1067))
            .expect("fixture image");
        journey.launch(env!("CARGO_BIN_EXE_image-viewer"), &["a-halves.png"]);
        journey.until("the viewer to map", |j| {
            j.windows()
                .iter()
                .any(|w| w.app_id.as_deref() == Some(APP_ID) && w.content.is_some())
        });

        let [x, y, width, _] = content(journey);
        let (stage_width, stage_height) = stage(journey);
        let centre = (x + 12 + stage_width / 2, y + 52 + stage_height / 2);
        let fit =
            (f64::from(stage_width) / SIDE.0 as f64).min(f64::from(stage_height) / SIDE.1 as f64);
        let fitted = (SIDE.0 as f64 / 2.0 * fit).round() as i32;
        let half = stage_width / 2;
        assert!(
            fitted + 40 < half,
            "the fixture must be larger than the stage"
        );
        until_red(journey, "the picture to fit the stage", fitted);

        journey.key("1");
        until_red(journey, "100% to show native pixels", half);
        journey.key("0");
        until_red(journey, "zoom to return to fit", fitted);

        journey.key("=");
        journey.until("a zoom key press to enlarge the picture", |j| {
            red(j) > fitted + 30
        });
        journey.key("-");
        until_red(journey, "zooming out to reach fit", fitted);

        // Chevrons and Open sit left of Close; the indicator is left of the chevrons.
        let indicator = (x + width - 304, y + 26);
        files_a::click(journey, indicator.0, indicator.1);
        until_red(journey, "the indicator to select 100%", half);
        files_a::drag(journey, centre, (centre.0 - 200, centre.1));
        until_red(journey, "a drag to pan the picture", half - 200);
        files_a::click(journey, indicator.0, indicator.1);
        until_red(journey, "the indicator to return to fit", fitted);

        journey.input(Input::PointerTo {
            x: f64::from(centre.0),
            y: f64::from(centre.1),
        });
        journey.send_key(LEFT_CTRL, true);
        journey.input(Input::Wheel { notches: 2 });
        journey.send_key(LEFT_CTRL, false);
        journey.until("Ctrl+wheel to zoom in", |j| red(j) > fitted + 30);
        journey.key("0");
        until_red(journey, "zoom to return to fit", fitted);

        journey.key("Right");
        journey.frames(60);
        journey.until_frame("the dusk picture", |frame: &Frame| {
            files_a::span(frame, centre.1, BLUE).is_none()
                && files_a::pixel(frame, centre.0, y + 56) != files_a::pixel(frame, x + 14, y + 56)
        });
        let stage = (x + 12, y + 52, width - 24);
        journey.key("1");
        let actual = settled(journey, stage, indicator, &[]);
        for _ in 0..4 {
            journey.key("=");
        }
        files_a::drag(journey, centre, (centre.0 - 200, centre.1 - 300));
        settled(journey, stage, indicator, &actual);
        journey.shot("zoomed");
    });
}

stilra_journey::catalog!(ZOOM);
