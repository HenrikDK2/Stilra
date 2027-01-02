//! A program keeps running while nothing shows its window.

use std::time::Duration;
use stilra_journey::compositor::Painter;
use stilra_journey::{Control, Journey, Meta, Options};

const HIDDEN_PROGRESS: Meta = Meta {
    name: "hidden_progress",
    risk: "a program that waits for its next frame stops doing anything else while its window \
           is hidden or the screen is off, so work left running overnight stands still",
    doc: "docs/usage/session.md#idle-and-power",
    paths: &[
        "packages/stilra-wm/main/src/render/frame_callbacks",
        "packages/stilra-wm/render/src",
    ],
    ..Meta::DEFAULT
};

/// How long the window stays hidden, and the frames it may draw then: about one a second.
const HIDDEN: Duration = Duration::from_secs(20);
const FRAMES: std::ops::RangeInclusive<u32> = 15..=21;

/// Frames `painter` drew while the clock ran for [`HIDDEN`].
fn frames_while_hidden(journey: &mut Journey, painter: &mut Painter) -> u32 {
    let before = painter.frames();

    for _ in 0..HIDDEN.as_millis() / 50 {
        journey.advance(Duration::from_millis(50));
        painter.settle(journey);
    }

    painter.frames() - before
}

#[test]
fn hidden_progress() {
    let options = Options {
        config: "idle {\n dim = off\n lock = off\n screen-off = 60s\n}\n".into(),
        ..Options::default()
    };

    stilra_journey::run(&HIDDEN_PROGRESS, options, |journey: &mut Journey| {
        let mut painter = Painter::open(journey, "worker", 0);
        painter.animate(journey);
        painter.until(journey, "the visible window to animate", |_, painter| {
            painter.frames() > 10
        });

        journey.key("Super+2");
        journey.until("the window to be hidden", |journey| {
            journey.window("worker").rect.is_none() && journey.animation().settled
        });
        let drawn = frames_while_hidden(journey, &mut painter);
        assert!(
            FRAMES.contains(&drawn),
            "{drawn} frames on a hidden workspace"
        );

        journey.key("Super+1");
        journey.until("the window to return", |journey| {
            journey.window("worker").rect.is_some() && journey.animation().settled
        });
        // No input for the 60 s until the screen goes off.
        for _ in 0..61 {
            journey.advance(Duration::from_secs(1));
            painter.settle(journey);
        }
        let drawn = frames_while_hidden(journey, &mut painter);
        assert!(
            FRAMES.contains(&drawn),
            "{drawn} frames with the screen off"
        );

        journey.key("Super+1");
        let before = painter.frames();
        painter.until(journey, "full speed after waking", |_, painter| {
            painter.frames() > before + 10
        });
    });
}

stilra_journey::catalog!(HIDDEN_PROGRESS);
