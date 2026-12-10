//! The focus indicator shows briefly after a focus change, only when the focus moved.
//!
//! The indicator draws the `outline` style in a colour nothing else uses, so a window
//! shows it exactly when the top edge of its border is that colour. Waits run on the
//! frozen clock: "fades" is `until` hidden, "stays hidden" samples every 100 ms for
//! 2 s of virtual time, the indicator's 0.9 s display could not slip between samples.

use stilra_journey::{Clock, Control, Input, Journey, KEY_LEFTMETA, Meta, Options, Pixels, frame};

const WINDOWS_INDICATOR_CONTEXT: Meta = Meta {
    name: "windows_indicator_context",
    risk: "the context focus indicator does not show after a keyboard, pointer or workspace \
           focus change, shows for a re-click or a single-window workspace, does not stay \
           while Super is held, or never fades",
    doc: "docs/behavior/behavior-windowing.md#focus-indicator",
    paths: &[
        "packages/wm/wm/src/render",
        "packages/wm/wm/src/input",
        "packages/wm/wm-input/src",
        "packages/wm/wm-gpu/src",
        "packages/wm/wm-effects/src",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey window_indicator.py focus_indicator and workspace_switch \
               keyboard and pointer steps (case windows; foot replaced by in-process test \
               clients; swipe and panel-click steps listed as follow-up)",
};

const WINDOWS_INDICATOR_OFF: Meta = Meta {
    name: "windows_indicator_off",
    risk: "focus-indicator = off still shows the indicator after a focus change or with \
           Super held",
    doc: "docs/behavior/behavior-windowing.md#focus-indicator",
    paths: &[
        "packages/wm/wm/src/render",
        "packages/wm/wm-gpu/src",
        "packages/wm/wm-effects/src",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey window_indicator.py step 'show nothing when the focus \
               indicator is disabled' (case windows)",
};

const WINDOWS_INDICATOR_ALWAYS: Meta = Meta {
    name: "windows_indicator_always",
    risk: "focus-indicator = always leaves the active outline on the window of the \
           workspace switched away from instead of the focused one",
    doc: "docs/behavior/behavior-windowing.md#focus-indicator",
    paths: &[
        "packages/wm/wm/src/render",
        "packages/wm/wm/src/state",
        "packages/wm/wm-gpu/src",
        "packages/wm/wm-effects/src",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey window_indicator.py step 'keep the active outline on the \
               focused window after a switch in always mode' (case windows)",
};

const MARK: u32 = 0xfd13b7;
const BASE: &str = "theme {\n outline-active = #fd13b7\n}\nfocus-indicator-style = outline\n";

fn options(mode: &str) -> Options {
    Options {
        config: format!("{BASE}focus-indicator = {mode}\n"),
        ..Options::default()
    }
}

/// App ids of the windows on screen whose top border edge shows the mark.
fn marked(journey: &mut Journey) -> Vec<String> {
    let shot = journey.frame();
    let mut found = Vec::new();

    for window in journey.windows() {
        let Some([x, y, w, _]) = window.rect else {
            continue;
        };

        if shot.count([x, y, w, 2], frame::rgb(MARK), 0) * 2 >= w as usize {
            found.push(window.app_id.unwrap_or_default());
        }
    }

    found
}

fn appears(journey: &mut Journey, what: &str) -> String {
    let mut shown = Vec::new();
    journey.until(what, |journey| {
        shown = marked(journey);
        !shown.is_empty()
    });
    assert_eq!(
        shown.len(),
        1,
        "{what}: one window shows the mark, not {shown:?}"
    );

    shown.remove(0)
}

/// Samples every 100 ms of virtual time, for at most 4 s: a frame readback costs more
/// than the frames between samples.
fn fades(journey: &mut Journey, what: &str) {
    for _ in 0..40 {
        if marked(journey).is_empty() {
            return;
        }

        journey.frames(6);
    }

    panic!("waiting for {what}: still shows the indicator after 4 s");
}

fn stays_hidden(journey: &mut Journey, what: &str) {
    for _ in 0..20 {
        journey.frames(12);
        let shown = marked(journey);
        assert!(shown.is_empty(), "{what}: {shown:?} shows the indicator");
    }
}

fn open(journey: &mut Journey, client: wm::testing::ClientId, app_id: &str) {
    let count = journey.windows().len();
    journey.client(client).create_window(app_id, 0x30_40_50);
    journey.until(&format!("{app_id} to map"), |journey| {
        journey.windows().len() > count && journey.window(app_id).rect.is_some()
    });
}

fn click(journey: &mut Journey, (x, y): (i32, i32)) {
    journey.input(Input::PointerTo {
        x: f64::from(x),
        y: f64::from(y),
    });

    for down in [true, false] {
        journey.input(Input::Button {
            code: stilra_journey::BUTTON_LEFT,
            down,
        });
    }
}

fn center(journey: &Journey, app_id: &str) -> (i32, i32) {
    let [x, y, w, h] = journey.window(app_id).rect.expect("laid out");

    (x + w / 2, y + h / 2)
}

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
        journey.input(Input::PointerTo {
            x: f64::from(point.0),
            y: f64::from(point.1),
        });
        let moved = appears(
            journey,
            "pointer focus to the right tile to show the indicator",
        );
        assert_eq!(
            moved, right,
            "pointer focus marks the window under the pointer"
        );
        fades(journey, "the pointer focus indicator to fade");
        click(journey, point);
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
        click(journey, center(journey, "indicator-g"));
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
