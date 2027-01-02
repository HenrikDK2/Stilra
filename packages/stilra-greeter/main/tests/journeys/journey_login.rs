//! The fade from login to desktop: over a neutral frame copied from the greeter, every
//! presented frame of the session's reveal shows the desktop, never black, in SDR and
//! HDR. A handoff that fell back to black keeps the old black fade.

use stilra_journey::{Journey, Meta, Options, hdr};

const LOGIN_NO_BLACK: Meta = Meta {
    name: "login_no_black",
    risk: "the screen goes black between the login screen and the desktop: the session \
           fades in from black over the greeter's copied picture",
    doc: "docs/usage/display-handoff.md#greeter-display-handoff",
    paths: &[
        "packages/stilra-wm/main/src/render/animation/login.rs",
        "packages/stilra-wm/main/src/render/animation/session.rs",
        "packages/stilra-wm/backend-display/src/handoff.rs",
        "packages/stilra-wm/backend-display/src/handoff",
        "packages/stilra-wm/kms/src/keeper.rs",
        "packages/stilra-wm/render/src/animation/login.rs",
        "packages/stilra-wm/render/src/animation/session.rs",
        "packages/stilra-wm/state/src/anim/session.rs",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

/// Long enough to cover the 300 ms reveal and its first flip, at 120 Hz.
const FRAMES: u32 = 48;

/// Whether nearly every sampled pixel is black.
fn black(samples: impl Iterator<Item = u16>, dark: u16) -> bool {
    let (mut total, mut dim) = (0, 0);
    for value in samples {
        total += 1;
        dim += usize::from(value <= dark);
    }
    dim * 10 >= total * 9
}

/// The brightest channel of each sampled pixel of the presented frame.
fn sdr_black(journey: &mut Journey) -> bool {
    let frame = journey.frame();
    let pixels = frame.bgra.as_chunks::<4>().0.iter().step_by(97);
    black(pixels.map(|p| u16::from(p[0].max(p[1]).max(p[2]))), 8)
}

fn hdr_black(journey: &mut Journey) -> bool {
    journey.settle();
    let codes = journey.codes();
    let grid = (0..codes.height)
        .step_by(16)
        .flat_map(|y| (0..codes.width).step_by(16).map(move |x| (x, y)));
    let maxima = grid.map(|(x, y)| codes.at(x, y).into_iter().max().unwrap_or(0));
    black(maxima, 70)
}

/// Each presented frame of the reveal, first to last: whether it is black.
fn reveal(journey: &mut Journey, content: bool, is_black: fn(&mut Journey) -> bool) -> Vec<bool> {
    assert!(!is_black(journey), "the desktop shows before the handoff");
    let shading = journey.login_reveal(content);
    assert_eq!(
        shading, !content,
        "the black reveal runs only without content"
    );
    (0..FRAMES)
        .map(|_| {
            let shown = is_black(journey);
            journey.frames(1);
            shown
        })
        .collect()
}

fn options() -> Options {
    Options {
        animations: true,
        ..Options::default()
    }
}

#[test]
fn login_no_black() {
    stilra_journey::run(&LOGIN_NO_BLACK, options(), |journey| {
        let frames = reveal(journey, true, sdr_black);
        assert!(
            frames.iter().all(|black| !black),
            "a black frame: {frames:?}"
        );
    });
}

#[test]
fn login_no_black_hdr() {
    stilra_journey::run(&LOGIN_NO_BLACK, options(), |journey| {
        journey.fixture_edid(&hdr::edid(&hdr::PRIMARIES));
        let config = hdr::config(Some("yes"), "", "").replace("enabled = no", "enabled = yes");
        let errors = journey.configure(&config);
        assert_eq!(errors, Vec::<String>::new());
        journey.until("HDR signalling", |j| j.signals_hdr());
        let frames = reveal(journey, true, hdr_black);
        assert!(
            frames.iter().all(|black| !black),
            "a black frame: {frames:?}"
        );
    });
}

/// Without a proven copy the neutral frame was black, so the old fade stays: the case
/// also shows the check sees a black reveal frame.
#[test]
fn login_no_black_fallback() {
    stilra_journey::run(&LOGIN_NO_BLACK, options(), |journey| {
        let frames = reveal(journey, false, sdr_black);
        assert!(frames[0], "the fallback fades in from black: {frames:?}");
        assert!(!frames[FRAMES as usize - 1], "the fade ends: {frames:?}");
    });
}

stilra_journey::catalog!(LOGIN_NO_BLACK);
