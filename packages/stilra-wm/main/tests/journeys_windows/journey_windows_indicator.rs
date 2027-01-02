//! The focus indicator shows briefly after a focus change, only when the focus moved.
//!
//! The indicator draws the `outline` style in a colour nothing else uses, so a window
//! shows it exactly when the top edge of its border is that colour. Waits run on the
//! frozen clock: "fades" is `until` hidden, "stays hidden" samples every 100 ms for
//! 2 s of virtual time, the indicator's 0.9 s display could not slip between samples.

use crate::indicator_support::{appears, center, fades, marked, open, options, stays_hidden};
use stilra_journey::{Journey, KEY_LEFTMETA, Meta};

const WINDOWS_INDICATOR_CONTEXT: Meta = Meta {
    name: "windows_indicator_context",
    risk: "the context focus indicator does not show after a keyboard, pointer or workspace \
           focus change, shows for a re-click or a single-window workspace, does not stay \
           while Super is held, or never fades",
    doc: "docs/usage/desktop.md#focus-indicator",
    paths: &[
        "packages/stilra-wm/main/src/render",
        "packages/stilra-wm/main/src/input",
        "packages/stilra-wm/input/src",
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
        "packages/stilra-wm/render/src",
        "packages/stilra-wm/scanout-model/src",
        "packages/stilra-wm/scene/src",
        "packages/stilra-wm/seat-model/src",
        "packages/stilra-wm/state/src",
        "packages/stilra-wm/view-model/src",
        "packages/stilra-wm/window/src",
        "packages/stilra-wm/input-base/src",
        "packages/stilra-wm/window-ops/src/overview.rs",
        "packages/stilra-wm/commit-apply/src",
        "packages/stilra-wm/testbed/src",
        "packages/stilra-wm/window-ops/src",
        "packages/stilra-wm/core/api/src",
        "packages/stilra-wm/input-ops/src",
        "packages/stilra-wm/main/tests/unit/render",
    ],
    replaces: "python journey window_indicator.py focus_indicator and workspace_switch \
               keyboard and pointer steps (case windows; foot replaced by in-process test \
               clients; swipe and panel-click steps listed as follow-up)",
    ..Meta::DEFAULT
};

const WINDOWS_INDICATOR_OFF: Meta = Meta {
    name: "windows_indicator_off",
    risk: "focus-indicator = off still shows the indicator after a focus change or with \
           Super held",
    doc: "docs/usage/desktop.md#focus-indicator",
    paths: &[
        "packages/stilra-wm/main/src/render",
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
        "packages/stilra-wm/render/src",
        "packages/stilra-wm/scanout-model/src",
        "packages/stilra-wm/scene/src",
        "packages/stilra-wm/state/src",
        "packages/stilra-wm/view-model/src",
        "packages/stilra-wm/window/src",
        "packages/stilra-wm/window-ops/src/overview.rs",
        "packages/stilra-wm/commit-apply/src",
        "packages/stilra-wm/testbed/src",
        "packages/stilra-wm/core/api/src",
        "packages/stilra-wm/main/tests/unit/render",
        "packages/stilra-wm/window-ops/src",
    ],
    replaces: "python journey window_indicator.py step 'show nothing when the focus \
               indicator is disabled' (case windows)",
    ..Meta::DEFAULT
};

const WINDOWS_INDICATOR_ALWAYS: Meta = Meta {
    name: "windows_indicator_always",
    risk: "focus-indicator = always leaves the active outline on the window of the \
           workspace switched away from instead of the focused one",
    doc: "docs/usage/desktop.md#focus-indicator",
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
    replaces: "python journey window_indicator.py step 'keep the active outline on the \
               focused window after a switch in always mode' (case windows)",
    ..Meta::DEFAULT
};

#[test]
fn windows_indicator_context() {
    stilra_journey::run(&WINDOWS_INDICATOR_CONTEXT, options("context"), |journey| {
        let client = journey.add_client();
        open(journey, client, "indicator-a");
        open(journey, client, "indicator-b");
        fades(journey, "opening a window to leave the indicator hidden");

        // The newest window takes the left master tile and the focus.
        journey.key("Super+Right");
        let right = appears(journey, "Super+Right to show the indicator");
        fades(journey, "the keyboard focus indicator to fade");
        journey.key("Super+Left");
        let left = appears(journey, "Super+Left to show the indicator");
        fades(journey, "the indicator to fade after Super+Left");
        assert_ne!(left, right, "the indicator follows the focus");

        let point = center(journey, &right);
        journey.pointer_to(point.0, point.1);
        let moved = appears(
            journey,
            "pointer focus to the right tile to show the indicator",
        );
        assert_eq!(
            moved, right,
            "pointer focus marks the window under the pointer"
        );
        fades(journey, "the pointer focus indicator to fade");
        journey.click(point.0, point.1);
        stays_hidden(journey, "re-clicking the focused window");

        journey.send_key(KEY_LEFTMETA, true);
        appears(journey, "holding Super to show the indicator");
        journey.frames(180);
        assert_eq!(
            marked(journey).len(),
            1,
            "held Super keeps the indicator past 1.5 s"
        );
        journey.send_key(KEY_LEFTMETA, false);
        fades(journey, "releasing Super to fade the indicator");

        // Workspace bindings are keyboard focus changes.
        let home = appears_after(journey, "Super+4", "Super+4 then Super+1");
        open(journey, client, "indicator-e");
        open(journey, client, "indicator-f");
        journey.key("Super+Right");
        fades(journey, "the focus change on workspace 4 to fade");
        journey.key("Super+1");
        let first = appears(journey, "Super+1 to show the indicator");
        assert_eq!(first, home, "workspace 1 marks its focused window");
        fades(journey, "the workspace switch indicator to fade");
        journey.key("Super+4");
        let fourth = appears(journey, "Super+4 to show the indicator");
        assert_eq!(
            fourth, "indicator-e",
            "workspace 4 marks its remembered focus"
        );
        fades(journey, "the switch-back indicator to fade");

        journey.key("Super+2");
        open(journey, client, "indicator-g");
        journey.key("Super+1");
        appears(journey, "Super+1 to show the indicator");
        fades(
            journey,
            "the indicator to fade before the single-window probe",
        );
        journey.key("Super+2");
        stays_hidden(journey, "switching to a single-window workspace");
        let (x, y) = center(journey, "indicator-g");
        journey.click(x, y);
        stays_hidden(journey, "clicking the only window of a workspace");
    });
}

/// Switches with `away`, back with Super+1, and returns the window marked at home.
fn appears_after(journey: &mut Journey, away: &str, what: &str) -> String {
    journey.key(away);
    journey.frames(1);
    journey.key("Super+1");
    let home = appears(journey, what);
    fades(journey, "the workspace switch indicator to fade");
    journey.key(away);
    journey.frames(1);
    fades(journey, "the empty workspace to show no indicator");

    home
}

#[test]
fn windows_indicator_off() {
    stilra_journey::run(&WINDOWS_INDICATOR_OFF, options("off"), |journey| {
        let client = journey.add_client();
        open(journey, client, "indicator-a");
        open(journey, client, "indicator-c");
        journey.key("Super+Right");
        stays_hidden(journey, "a focus change with the indicator off");
        journey.send_key(KEY_LEFTMETA, true);
        stays_hidden(journey, "holding Super with the indicator off");
        journey.send_key(KEY_LEFTMETA, false);
    });
}

#[test]
fn windows_indicator_always() {
    stilra_journey::run(&WINDOWS_INDICATOR_ALWAYS, options("always"), |journey| {
        let client = journey.add_client();
        open(journey, client, "indicator-a");
        open(journey, client, "indicator-b");
        journey.key("Super+4");
        open(journey, client, "indicator-e");
        open(journey, client, "indicator-f");
        journey.key("Super+Right");
        journey.frames(1);

        for (combo, expected) in [
            ("Super+1", "indicator-b"),
            ("Super+4", "indicator-e"),
            ("Super+1", "indicator-b"),
        ] {
            journey.key(combo);
            journey.frames(1);
            assert_eq!(
                marked(journey),
                [expected],
                "{combo}: the always outline marks the focused window"
            );
        }
    });
}

stilra_journey::catalog!(
    WINDOWS_INDICATOR_CONTEXT,
    WINDOWS_INDICATOR_OFF,
    WINDOWS_INDICATOR_ALWAYS
);
