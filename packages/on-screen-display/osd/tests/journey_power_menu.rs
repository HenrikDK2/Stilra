//! The power menu tints a row on hover and press, drops the press when the pointer
//! leaves, opens a confirmation for Log out, returns on Cancel, and Escape leaves no mark.

use stilra_journey::frame::{self, Rect};
use stilra_journey::{BUTTON_LEFT, Clock, Control, Frame, Input, Journey, Meta, Options};

const OSD_POWER_MENU: Meta = Meta {
    name: "osd_power_menu",
    risk: "a power row shows no hover or press tint, keeps a press after the pointer left \
           it, the Log out confirmation does not open or cancel, or Escape leaves the menu \
           drawn",
    doc: "docs/behavior/behavior-surfaces.md#osd",
    paths: &[
        "packages/on-screen-display/osd",
        "libs/facade/app/src/overlay",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey shell_cases.py osd 'open and cancel power menu' + \
               pointer_feedback.check_power_menu_feedback (pointer cursor shape not ported)",
};

const OSD: &str = env!("CARGO_BIN_EXE_osd");
/// Card geometry for the 1280x800 output (power/layout.rs): 232x184 popup card, centered,
/// 32 px rows from y = 320.
const CENTER: (i32, i32) = (640, 400);
const AWAY: (i32, i32) = (100, 100);
/// Frames covering the 80 ms tint fade at 120 Hz, with margin.
const TINT_FRAMES: u32 = 12;

fn row_point(index: i32) -> (i32, i32) {
    (CENTER.0, 320 + 16 + 32 * index)
}

fn area((x, y): (i32, i32)) -> Rect {
    [x - 11, y - 10, 22, 20]
}

fn pointer(journey: &mut Journey, (x, y): (i32, i32)) {
    journey.input(Input::PointerTo {
        x: f64::from(x),
        y: f64::from(y),
    });
}

fn button(journey: &mut Journey, down: bool) {
    journey.input(Input::Button {
        code: BUTTON_LEFT,
        down,
    });
}

fn region_differs(before: &Frame, after: &Frame, rect: Rect, over: u8) -> bool {
    frame::max_difference(before, after, rect) > over
}

/// The tint fade lasts 80 ms (`TINT_DURATION_NS`, pointer_feedback.rs): step the virtual clock
/// past it, then wait for two equal frames, so a reference frame is never taken mid-fade.
fn settled(journey: &mut Journey, rect: Rect) -> Frame {
    journey.frames(TINT_FRAMES);
    let mut last = journey.frame();
    journey.until("the tint to settle", |j| {
        let next = j.frame();
        let still = !region_differs(&next, &last, rect, 0);
        last = next;
        still
    });

    last
}

/// Hover tints, a press tints more, leaving drops the press, re-entering shows hover.
fn button_feedback(journey: &mut Journey, point: (i32, i32)) {
    let rect = area(point);
    pointer(journey, AWAY);
    let before = settled(journey, rect);

    pointer(journey, point);
    journey.until_frame(&format!("hover tint at {point:?}"), |f| {
        region_differs(f, &before, rect, 3)
    });
    let hover = settled(journey, rect);
    button(journey, true);
    journey.until_frame(&format!("press tint at {point:?}"), |f| {
        region_differs(f, &hover, rect, 2)
    });
    let pressed = settled(journey, rect);
    pointer(journey, AWAY);
    journey.until_frame(&format!("press to drop at {point:?}"), |f| {
        !region_differs(f, &before, rect, 3)
    });
    pointer(journey, point);
    let again = journey.until_frame("hover again", |f| !region_differs(f, &hover, rect, 3));
    assert!(
        region_differs(&again, &pressed, rect, 2),
        "re-entering with the button held shows hover, not the press, at {point:?}"
    );
    button(journey, false);
}

#[test]
fn osd_power_menu() {
    stilra_journey::run(
        &OSD_POWER_MENU,
        Options::default(),
        |journey: &mut Journey| {
            let before = journey.frame();
            let osd = journey.launch(OSD, &["power"]);
            journey.until("the power menu to map", |j| j.layer("osd-power").is_some());
            let menu = journey.until_frame("the scrim and card", |f| {
                frame::changed(f, &before, 8).is_some()
            });
            let card = [520, 304, 240, 192];
            assert!(
                region_differs(&menu, &before, card, 8),
                "the card is drawn centered"
            );

            // The focused row shows the hover look, so move the focus off the row under test.
            let mut focus = 0;

            for row in 0..5 {
                if focus == row {
                    journey.key("Down");
                    focus = (focus + 1) % 5;
                }

                button_feedback(journey, row_point(row));
            }

            assert!(
                journey.layer("osd-power").is_some(),
                "a cancelled press runs nothing"
            );

            // Log out asks first; Cancel returns to the list.
            pointer(journey, AWAY);
            journey.frames(1);
            let title = [440, 343, 280, 36];
            let list = journey.frame();
            pointer(journey, row_point(1));
            button(journey, true);
            button(journey, false);
            let confirm = journey.until_frame("the Log out confirmation", |f| {
                region_differs(f, &list, title, 45)
            });
            // Cancel on the shared Modal footer (power/layout.rs `modal().actions()`).
            pointer(journey, (656, 434));
            button(journey, true);
            button(journey, false);
            journey.until_frame("Cancel to return to the list", |f| {
                region_differs(f, &confirm, title, 45)
            });
            assert!(
                journey.layer("osd-power").is_some(),
                "Cancel keeps the menu open"
            );

            journey.key("Escape");
            assert!(journey.until_exit(osd), "the menu exits cleanly on Escape");
            journey.until_frame("the menu to disappear", |f| {
                !region_differs(f, &before, [460, 240, 360, 320], 2)
            });
        },
    );
}

stilra_journey::catalog!(OSD_POWER_MENU);
