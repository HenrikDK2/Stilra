//! Direct capture consent: a screencopy client (the dev shell's `grim`, as in the
//! Python suite) asks wm for the output, wm asks the portal, and the consent card
//! decides. Deny starts focused; Allow only answers once armed.
//!
//! grim binds the toplevel list as well as capturing the output, so wm holds
//! both and the portal shows one card per hold, in turn.

use stilra_journey::frame::max_difference;
use stilra_journey::portalshare::{self, Desk};
use stilra_journey::{Clock, Control, Frame, Journey, Meta, Options, Pixels, Rect};

const CONSENT: Meta = Meta {
    name: "portal_direct_consent",
    risk: "a direct capture client gets the output after Deny, a click on Allow before it \
           arms grants capture, or Allow does not let the capture through",
    doc: "docs/behavior/behavior-capture.md#screen-sharing",
    paths: &[
        "packages/wm/wm-portal/src/picker/consent.rs",
        "packages/wm/wm-portal/src/compositor",
        "packages/wm/wm/src/handlers/capture",
        "packages/wm/wm/src/capture",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/portal_cases.py direct_consent (case portal, step 'deny direct \
               capture after exercising consent buttons and remember choices')",
};
stilra_journey::catalog!(CONSENT);

const SIZE: (i32, i32) = (1670, 939);
/// Consent card buttons (560x330 centred; portal_cases.py logical points).
const DENY: (i32, i32) = (883, 594);
const ALLOW: (i32, i32) = (1000, 594);
/// A patch of the Allow button fill, clear of its label.
const ALLOW_FILL: Rect = [956, 576, 8, 8];
/// Allow fill as drawn: disabled until wm-portal arms it on its own clock
/// (`ARM_MS`, real time), then the accent, lighter under the pointer.
const DISABLED: [u8; 3] = [33, 35, 40];
const ARMED: [u8; 3] = [245, 165, 36];
const HOT: [u8; 3] = [246, 170, 48];
/// The card's Source value: "Window" for the list gate, "Screen WM-1" for the output.
const SOURCE_RECT: Rect = [650, 394, 300, 22];
/// Holds grim can raise: the toplevel list gate and the output session.
const MAX_CARDS: usize = 2;

fn allow_is(frame: &Frame, looks: &[[u8; 3]]) -> bool {
    looks
        .iter()
        .any(|&color| frame.uniform(ALLOW_FILL, color, 2))
}

/// Waits for the next card to be drawn or for `app` to end; true when a card is up.
fn next_card(journey: &mut Journey, desk: &mut Desk, app: usize) -> bool {
    desk.until(
        journey,
        "a consent card or the client to exit",
        |journey, _| {
            let drawn = journey.layer("wm-share").is_some()
                && allow_is(&journey.frame(), &[DISABLED, ARMED, HOT]);
            drawn || journey.app(app).exited().is_some()
        },
    );
    journey.layer("wm-share").is_some()
}

/// Waits for Allow to arm.
fn armed(journey: &mut Journey, desk: &mut Desk) -> Frame {
    desk.until_frame(journey, "Allow to arm", |frame| {
        allow_is(frame, &[ARMED, HOT])
    })
}

/// Clicks `at` on the card and waits for the card to go.
fn answer(journey: &mut Journey, desk: &mut Desk, at: (i32, i32)) {
    portalshare::click(journey, at.0, at.1);
    desk.until(journey, "the card to close", |journey, _| {
        journey.layer("wm-share").is_none()
    });
}

#[test]
fn portal_direct_consent() {
    let options = Options {
        size: SIZE,
        ..Options::default()
    };

    stilra_journey::run(&CONSENT, options, |journey: &mut Journey| {
        let mut desk = Desk::start(journey);
        desk.wm_portal(journey, env!("CARGO_BIN_EXE_wm-portal"), &[]);
        let denied = journey.home().join("denied.png");
        let granted = journey.home().join("granted.png");

        let grim = journey.launch("grim", &["denied.png"]);
        let mut cards = 0;

        while next_card(journey, &mut desk, grim) {
            cards += 1;
            assert!(
                cards <= MAX_CARDS,
                "Deny on {MAX_CARDS} cards did not end the capture"
            );
            answer(journey, &mut desk, DENY);
        }

        assert!(cards > 0, "grim exited without asking");
        assert!(!journey.until_exit(grim), "grim captured after Deny");
        assert!(
            !denied.exists(),
            "a denied capture wrote {}",
            denied.display()
        );

        let grim = journey.launch("grim", &["granted.png"]);
        assert!(
            next_card(journey, &mut desk, grim),
            "grim exited without asking"
        );
        // Within the arming time Allow does nothing. wm-portal handles the click long
        // before its arming timer fires, so once Allow lights up the same card must
        // still be there (not the next hold's) and grim must still be waiting.
        let card = journey.frame();
        assert!(
            allow_is(&card, &[DISABLED]),
            "Allow was armed when the card appeared"
        );
        portalshare::click(journey, ALLOW.0, ALLOW.1);
        let lit = armed(journey, &mut desk);
        assert!(
            journey.layer("wm-share").is_some(),
            "Allow answered before it armed"
        );
        let source = max_difference(&card, &lit, SOURCE_RECT);
        assert_eq!(
            source, 0,
            "Allow answered before it armed: the next hold's card is up"
        );
        assert!(
            journey.app(grim).exited().is_none(),
            "grim finished before Allow armed"
        );
        let mut cards = 0;

        loop {
            cards += 1;
            assert!(
                cards <= MAX_CARDS,
                "Allow on {MAX_CARDS} cards did not let grim finish"
            );

            if cards > 1 {
                armed(journey, &mut desk);
            }

            answer(journey, &mut desk, ALLOW);

            if !next_card(journey, &mut desk, grim) {
                break;
            }
        }

        assert!(
            journey.until_exit(grim),
            "grim failed after Allow: {}",
            journey.app(grim).log()
        );
        let image = stilra_image::decode(&std::fs::read(&granted).expect("the granted capture"))
            .expect("decode the capture");
        assert_eq!(
            (image.width, image.height),
            (SIZE.0 as usize, SIZE.1 as usize)
        );
    });
}
