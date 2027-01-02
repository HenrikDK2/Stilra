//! Direct capture consent: a screencopy client (the dev shell's `grim`, as in the
//! Python suite) asks wm for the output, wm asks the portal, and the consent card
//! decides. Deny starts focused; Allow only answers once armed.
//!
//! grim binds the toplevel list as well as capturing the output, so wm holds
//! both and the portal shows one card per hold, in turn.

use stilra_journey::frame::{self, max_difference};
use stilra_journey::portalshare::{self, Desk};
use stilra_journey::{Frame, Journey, Meta, Options, Pixels, Rect};

const CONSENT: Meta = Meta {
    name: "portal_direct_consent",
    risk: "a direct capture client gets the output after Deny, a click on Allow before it \
           arms grants capture, or Allow does not let the capture through",
    doc: "docs/usage/capture.md#screen-sharing",
    paths: &[
        "packages/stilra-wm/portal-picker/src/consent.rs",
        "packages/stilra-wm/portal-core/src/compositor",
        "packages/stilra-wm/main/tests/unit/handlers/capture",
        "packages/stilra-wm/main/src/capture",
        "packages/stilra-wm/capture/src",
        "packages/stilra-wm/capture-model/src",
        "packages/stilra-wm/capture-ops/src",
        "packages/stilra-wm/capture-window/src",
        "packages/stilra-wm/commit-intake/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/render/src",
        "packages/stilra-wm/scene/src",
        "packages/stilra-wm/window/src",
        "packages/stilra-wm/capture-proto/src",
        "packages/stilra-wm/commit-pixels/src",
        "packages/stilra-wm/main/tests/unit/capture",
        "packages/stilra-wm/state/src",
    ],
    replaces: "python journey portal_cases.py direct_consent (case portal, step 'deny direct \
               capture after exercising consent buttons and remember choices')",
    ..Meta::DEFAULT
};
stilra_journey::catalog!(CONSENT);

const SIZE: (i32, i32) = (1670, 939);
/// Consent card button columns (portal_consent.py logical points: Deny 807-895, Allow
/// 903-1027). The card is content-sized around the client's executable path, which
/// wraps differently per checkout, so rows are found from the card's bottom edge.
const DENY_X: i32 = 851;
const ALLOW_X: i32 = 965;
/// Button centre and fill patch (clear of the label) above the card's bottom border.
const BUTTON_ABOVE_BOTTOM: i32 = 39;
const FILL_ABOVE_BOTTOM: i32 = 52;
/// Allow fill as drawn: disabled until wm-portal arms it on its own clock
/// (`ARM_MS`, real time), then the accent, lighter under the pointer.
const DISABLED: [u8; 3] = [33, 35, 40];
const ARMED: [u8; 3] = [245, 165, 36];
const HOT: [u8; 3] = [246, 170, 48];
/// Holds grim can raise: the toplevel list gate and the output session.
const MAX_CARDS: usize = 2;

/// The card's `(top, bottom)` border rows on the centre column, if a card is drawn.
fn card(frame: &Frame) -> Option<(i32, i32)> {
    let column: Vec<_> = frame.pixels([SIZE.0 / 2, 0, 1, SIZE.1]).collect();
    let scrim = column.first()?.2;
    let edge = |&&(_, _, pixel): &&(i32, i32, [u8; 3])| frame::distance(pixel, scrim) > 16;
    let top = column.iter().find(edge)?.1;
    let bottom = column.iter().rev().find(edge)?.1;

    (bottom - top > 2 * FILL_ABOVE_BOTTOM).then_some((top, bottom))
}

/// `x` on the action row of the card in `frame`.
fn button(frame: &Frame, x: i32) -> (i32, i32) {
    let (_, bottom) = card(frame).expect("a consent card");

    (x, bottom - BUTTON_ABOVE_BOTTOM)
}

fn allow_is(frame: &Frame, looks: &[[u8; 3]]) -> bool {
    let Some((_, bottom)) = card(frame) else {
        return false;
    };

    let fill = [ALLOW_X - 47, bottom - FILL_ABOVE_BOTTOM, 8, 8];

    looks.iter().any(|&color| frame.uniform(fill, color, 2))
}

/// The card's title, which names the client and the source.
fn title(frame: &Frame) -> Rect {
    let (top, _) = card(frame).expect("a consent card");

    [644, top + 24, 384, 52]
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

/// Clicks column `x` on the card's action row and waits for that card to go. The portal
/// may map the next hold's card within the same round, so "no card" is never seen: the
/// answered card is told from the next by its surface id.
fn answer(journey: &mut Journey, desk: &mut Desk, x: i32) {
    let card = journey.layer("wm-share").expect("a consent card").id;
    let at = button(&journey.frame(), x);
    portalshare::click(journey, at.0, at.1);
    desk.until(journey, "the card to close", |journey, _| {
        journey
            .layer("wm-share")
            .is_none_or(|layer| layer.id != card)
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
        desk.wm_portal(journey, env!("CARGO_BIN_EXE_stilra-portal"), &[]);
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
            answer(journey, &mut desk, DENY_X);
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
        let shown = journey.frame();
        assert!(
            allow_is(&shown, &[DISABLED]),
            "Allow was armed when the card appeared"
        );
        let allow = button(&shown, ALLOW_X);
        portalshare::click(journey, allow.0, allow.1);
        let lit = armed(journey, &mut desk);
        assert!(
            journey.layer("wm-share").is_some(),
            "Allow answered before it armed"
        );
        let source = max_difference(&shown, &lit, title(&shown));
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

            answer(journey, &mut desk, ALLOW_X);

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
