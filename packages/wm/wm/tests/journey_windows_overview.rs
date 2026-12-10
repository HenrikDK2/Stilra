//! Super+W opens the workspace overview over time and releasing Super restores the desktop.
//!
//! On the frozen clock every opening frame is stepped and sampled exactly, so the
//! intermediate frame Python's `windows` case raced to catch is always observed.

use stilra_journey::{Clock, Control, Frame, Input, Journey, KEY_LEFTMETA, Meta, Options, frame};

const WINDOWS_OVERVIEW_OPENING: Meta = Meta {
    name: "windows_overview_opening",
    risk: "Super+W jumps straight to the finished overview with no opening frame, or \
           releasing Super during the opening leaves a blurred or dimmed desktop behind",
    doc: "docs/behavior/behavior-input.md#keybindings",
    paths: &[
        "packages/wm/wm/src/render",
        "packages/wm/wm/src/state",
        "packages/wm/wm-gpu/src",
        "packages/wm/wm-effects/src",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey window_overview.py step 'release Super during the opening fade \
               and clear the whole desktop' (case windows; the flaky 'Super+W showed no \
               intermediate opening frame' race is stepped on the frozen clock)",
};

const KEY_W: u32 = 17;

fn differs(first: &Frame, second: &Frame) -> u8 {
    let full = [0, 0, first.width as i32, first.height as i32];

    frame::max_difference(first, second, full)
}

fn open_overview(journey: &mut Journey) {
    journey.send_key(KEY_LEFTMETA, true);
    journey.input(Input::Key {
        code: KEY_W,
        down: true,
    });
    journey.input(Input::Key {
        code: KEY_W,
        down: false,
    });
}

#[test]
fn windows_overview_opening() {
    let options = Options {
        config: "animations {\n enabled = yes\n workspace = linear 240ms\n}\n".into(),
        ..Options::default()
    };

    stilra_journey::run(&WINDOWS_OVERVIEW_OPENING, options, |journey| {
        let client = journey.add_client();
        journey
            .client(client)
            .create_window("journey-a", 0xe0_30_20);
        journey.until("journey-a to settle", |journey| {
            !journey.windows().is_empty() && journey.animation().settled
        });
        journey.frames(1);
        let sharp = journey.frame();

        // The finished overview, for comparison; releasing Super picks the workspace.
        open_overview(journey);
        journey.until("the overview to open", |j| j.animation().settled);
        let overview = journey.frame();
        assert!(
            differs(&sharp, &overview) > 16,
            "Super+W shows the overview"
        );
        journey.send_key(KEY_LEFTMETA, false);
        journey.until("the overview to close", |j| j.animation().settled);
        journey.frames(1);
        assert!(
            differs(&sharp, &journey.frame()) <= 2,
            "the desktop is sharp again"
        );

        open_overview(journey);
        journey.frames(1);
        let opening = journey.frame();
        assert!(journey.animation().running, "the overview opens over time");
        assert!(
            differs(&sharp, &opening) > 4 && differs(&overview, &opening) > 4,
            "Super+W showed no intermediate opening frame"
        );

        journey.send_key(KEY_LEFTMETA, false);
        journey.until("the overview to close", |j| j.animation().settled);
        journey.frames(1);
        let restored = differs(&sharp, &journey.frame());

        if restored > 2 {
            journey.shot("released");
        }

        assert!(
            restored <= 2,
            "releasing Super during the opening left the desktop changed by {restored}"
        );
        assert_eq!(
            journey.workspace(),
            0,
            "the release picked the current workspace"
        );
    });
}

stilra_journey::catalog!(WINDOWS_OVERVIEW_OPENING);
