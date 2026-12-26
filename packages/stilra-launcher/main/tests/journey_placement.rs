//! Seek opens a quarter down the output, answers arithmetic, and Escape dismisses it.

use stilra_journey::{Frame, Journey, Meta, Options, frame};

const SEEK_PLACEMENT: Meta = Meta {
    name: "seek_placement",
    risk: "Seek opens off its quarter-down place, draws outside its card, does not answer \
           typed arithmetic, or leaves a mark or keeps running after Escape",
    doc: "docs/usage/capture.md#seek",
    paths: &[
        "packages/stilra-launcher/main",
        "libs/facade/app/src/overlay",
    ],
    replaces: "python journey seek.py placement (case launcher, step 'open Seek with the \
               default Super+Space shortcut')",
    ..Meta::DEFAULT
};

const NAMESPACE: &str = "stilra-seek";
/// Logical card size (`Overlay::dialog` in src/main.rs).
const CARD: (i32, i32) = (560, 272);

/// Output position of card point `(x, y)` (seek.py `position` at scale 1).
fn position(frame: &Frame, (x, y): (i32, i32)) -> (i32, i32) {
    let (width, height) = (frame.width as i32, frame.height as i32);
    let card = CARD.0.min(width - 32);
    let top = (height / 4).min(height - CARD.1 - 16).max(0);

    (width / 2 + x - card / 2, top + y)
}

fn pixel(frame: &Frame, (x, y): (i32, i32)) -> [u8; 3] {
    frame.rgb(x as usize, y as usize)
}

#[test]
fn seek_placement() {
    stilra_journey::run(
        &SEEK_PLACEMENT,
        Options::default(),
        |journey: &mut Journey| {
            let before = journey.frame();
            let seek = journey.launch(env!("CARGO_BIN_EXE_stilra-seek"), &[]);
            let (left, top) = position(&before, (0, 0));
            let (right, _) = position(&before, (CARD.0, 0));

            journey.until("Seek to map its layer", |journey| {
                journey.layer(NAMESPACE).is_some()
            });
            let opened = journey.until_frame("Seek to draw", |frame| {
                frame::changed(frame, &before, 0).is_some()
            });
            assert_eq!(
                top,
                opened.height as i32 / 4,
                "the card sits a quarter down"
            );

            for (x, y) in [(left + 8, top + 36), (right - 8, top + 36)] {
                assert_ne!(
                    pixel(&opened, (x, y)),
                    pixel(&before, (x, y)),
                    "the card covers ({x}, {y})"
                );
            }

            let middle = opened.width as i32 / 2;
            assert_eq!(
                pixel(&opened, (middle, top - 8)),
                pixel(&before, (middle, top - 8)),
                "nothing drawn above the card"
            );
            assert_ne!(
                pixel(&opened, (middle, top + 3)),
                pixel(&before, (middle, top + 3)),
                "the card starts at its top"
            );

            for x in [left - 15, right + 11] {
                let margin = [x, top + 32, 4, 8];
                let difference = frame::max_difference(&opened, &before, margin);
                assert!(
                    difference <= 8,
                    "drawn beside the card at {margin:?}: {difference}"
                );
            }

            journey.text("8*8");
            let (x, y) = position(&opened, (CARD.0 - 210, 14));
            let answer = [x, y, 80, 38];
            let first = journey.until_frame("Seek to answer 8*8", |frame| {
                frame::max_difference(frame, &opened, answer) > 48
            });

            journey.key("BackSpace");
            journey.text("9");
            journey.until_frame("72 to replace 64 inside the numeral area", |frame| {
                frame::max_difference(frame, &first, answer) > 48
                    && frame::max_difference(frame, &opened, answer) > 48
            });
            journey.key("Escape");
            assert!(journey.until_exit(seek), "Seek exits cleanly on Escape");
            let card = [left - 20, top - 20, CARD.0 + 40, CARD.1 + 40];
            let after = journey.until_frame("the card to disappear", |frame| {
                frame::max_difference(frame, &before, card) <= 2
            });
            assert!(
                frame::max_difference(&after, &before, [left, top, CARD.0, CARD.1]) <= 2,
                "no mark left"
            );
        },
    );
}

stilra_journey::catalog!(SEEK_PLACEMENT);
