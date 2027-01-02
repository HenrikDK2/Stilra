//! Super+W opens the workspace overview over time and releasing Super restores the desktop.
//!
//! On the frozen clock every opening frame is stepped and sampled exactly, so the
//! intermediate frame Python's `windows` case raced to catch is always observed.

use stilra_journey::frame::whole_difference;
use stilra_journey::{Control, Input, Journey, KEY_LEFTMETA, Meta, Options};

const WINDOWS_OVERVIEW_OPENING: Meta = Meta {
    name: "windows_overview_opening",
    risk: "Super+W jumps straight to the finished overview with no opening frame, or \
           releasing Super during the opening leaves a blurred or dimmed desktop behind",
    doc: "docs/usage/shortcuts.md#keybindings",
    paths: &[
        "packages/stilra-wm/main/src/render",
        "packages/stilra-wm/main/src/state",
        "packages/stilra-wm/gpu/src",
        "packages/stilra-wm/gpu-model/src",
        "packages/stilra-wm/effects/src",
        "packages/stilra-wm/anim/src",
        "packages/stilra-wm/capture-ops/src",
        "packages/stilra-wm/color-ops/src",
        "packages/stilra-wm/commit/src",
        "packages/stilra-wm/commit-dmabuf/src",
        "packages/stilra-wm/commit-intake/src",
        "packages/stilra-wm/commit-model/src",
        "packages/stilra-wm/commit-pixels/src",
        "packages/stilra-wm/commit-shm/src",
        "packages/stilra-wm/compose/src",
        "packages/stilra-wm/focus/src",
        "packages/stilra-wm/gpu-frame/src",
        "packages/stilra-wm/gpu-paint/src",
        "packages/stilra-wm/gpu-scene/src",
        "packages/stilra-wm/hdr/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/render/src",
        "packages/stilra-wm/scanout-model/src",
        "packages/stilra-wm/scene/src",
        "packages/stilra-wm/state/src",
        "packages/stilra-wm/surface-model/src",
        "packages/stilra-wm/view-model/src",
        "packages/stilra-wm/window/src",
        "packages/stilra-wm/window-ops/src/overview.rs",
        "packages/stilra-wm/commit-apply/src",
        "packages/stilra-wm/testbed/src",
        "packages/stilra-wm/backend-loop/src",
        "packages/stilra-wm/core/api/src",
        "packages/stilra-wm/main/tests/unit/render",
        "packages/stilra-wm/window-ops/src",
    ],
    replaces: "python journey window_overview.py step 'release Super during the opening fade \
               and clear the whole desktop' (case windows; the flaky 'Super+W showed no \
               intermediate opening frame' race is stepped on the frozen clock)",
    ..Meta::DEFAULT
};

const KEY_W: u32 = 17;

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
            whole_difference(&sharp, &overview) > 16,
            "Super+W shows the overview"
        );
        journey.send_key(KEY_LEFTMETA, false);
        journey.until("the overview to close", |j| j.animation().settled);
        journey.frames(1);
        assert!(
            whole_difference(&sharp, &journey.frame()) <= 2,
            "the desktop is sharp again"
        );

        open_overview(journey);
        journey.frames(1);
        let opening = journey.frame();
        assert!(journey.animation().running, "the overview opens over time");
        assert!(
            whole_difference(&sharp, &opening) > 4 && whole_difference(&overview, &opening) > 4,
            "Super+W showed no intermediate opening frame"
        );

        journey.send_key(KEY_LEFTMETA, false);
        journey.until("the overview to close", |j| j.animation().settled);
        journey.frames(1);
        let restored = whole_difference(&sharp, &journey.frame());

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
