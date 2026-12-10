//! X11 input hooks see middle and extra buttons pressed over Wayland-native windows, never
//! left/right, and a window-less hook gets no keys under the default `--xwayland-keys
//! rules`. Real Xwayland; see `xwayland/mod.rs`.

mod xwayland;

use std::path::{Path, PathBuf};
use stilra_fakes::x11_clients as clients;
use stilra_journey::{BUTTON_LEFT, Clock, Control, Journey, Meta, Options};
use xwayland::{QUIET, click, lines, point, serve_for, serve_until, x_client};

const XWAYLAND_BUTTONS: Meta = Meta {
    name: "xwayland_buttons",
    risk: "middle and extra buttons pressed over a Wayland-native window never reach an \
           X11 raw-event listener, or left/right buttons leak to it",
    doc: "docs/behavior/behavior-windowing.md#xwayland",
    paths: &[
        "packages/wm/wm/src/xwayland",
        "packages/wm/wm/src/input",
        "packages/wm/wm-input/src",
        "packages/wm/wm-xwayland/src",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey xwayland_buttons.py step 'an X11 raw-event listener sees \
               side buttons pressed over a native window' (case xwayland-buttons; foot \
               replaced by an in-process test client, the app-rule start by a stand-in \
               thread)",
};

const XWAYLAND_BUTTONS_HOOK: Meta = Meta {
    name: "xwayland_buttons_hook",
    risk: "a window-less X11 hook does not start Xwayland or see buttons, or receives keys \
           without a rule under the default --xwayland-keys rules",
    doc: "docs/behavior/behavior-windowing.md#xwayland",
    paths: &[
        "packages/wm/wm/src/xwayland",
        "packages/wm/wm/src/input",
        "packages/wm/wm-input/src",
        "packages/wm/wm-xwayland/src",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey xwayland_buttons.py hook_only (case xwayland-buttons)",
};

const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;
const BTN_SIDE: u32 = 0x113;
const BTN_EXTRA: u32 = 0x114;

/// A focused native window under the pointer and a buttons stand-in reset to `ready`.
fn listening(journey: &mut Journey, name: &str, bare: bool) -> PathBuf {
    let home = journey.home();
    let display = journey.listen_x11(&home);
    let log = home.join(format!("{name}.log"));
    let path = log.clone();
    let label = format!("journey-{name}");
    x_client(&display, move |x| {
        let _ = clients::buttons(x, &label, &path, bare);
    });
    serve_until(journey, "the X11 listener to be ready", |_| {
        lines(&log) == ["ready"]
    });
    // Mapped first, as in the Python case: the newer native window takes the left tile.
    serve_until(journey, "the X11 window to map", |j| {
        bare || !j.x_windows().is_empty()
    });

    let client = journey.add_client();
    journey.client(client).create_window("native", 0x20_40_60);
    journey.until("the native window to map", |j| {
        j.windows()
            .iter()
            .any(|w| w.app_id.as_deref() == Some("native"))
    });
    point(journey, (400, 500));
    click(journey, BUTTON_LEFT);
    serve_for(journey, QUIET);
    std::fs::write(&log, "ready\n").expect("reset the log");

    log
}

fn expect(journey: &mut Journey, log: &Path, want: &[&str]) {
    serve_until(journey, "the raw button events", |_| {
        lines(log).len() >= want.len()
    });
    serve_for(journey, QUIET);
    assert_eq!(lines(log), want);
}

#[test]
fn xwayland_buttons() {
    stilra_journey::run(&XWAYLAND_BUTTONS, Options::default(), |journey| {
        let log = listening(journey, "x11-buttons", false);

        for code in [BUTTON_LEFT, BTN_RIGHT, BTN_SIDE, BTN_EXTRA, BTN_MIDDLE] {
            click(journey, code);
        }

        // X buttons 8, 9 and 2 for side, extra and middle; raw only, never left/right.
        let want = [
            "ready",
            "raw press 8",
            "raw release 8",
            "raw press 9",
            "raw release 9",
            "raw press 2",
            "raw release 2",
        ];
        expect(journey, &log, &want);
    });
}

#[test]
fn xwayland_buttons_hook() {
    stilra_journey::run(&XWAYLAND_BUTTONS_HOOK, Options::default(), |journey| {
        let log = listening(journey, "x11-hook", true);
        click(journey, BTN_SIDE);
        journey.key("a");
        expect(journey, &log, &["ready", "raw press 8", "raw release 8"]);
    });
}

stilra_journey::catalog!(XWAYLAND_BUTTONS, XWAYLAND_BUTTONS_HOOK);
