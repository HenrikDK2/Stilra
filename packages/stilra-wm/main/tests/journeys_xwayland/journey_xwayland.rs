//! X11 input hooks see middle and extra buttons pressed over Wayland-native windows, never
//! left/right, and a window-less hook gets no keys under the default `--xwayland-keys
//! rules`. Real Xwayland; see `xwayland/mod.rs`.

use crate::xwayland;

use std::path::{Path, PathBuf};
use stilra_fakes::x11_clients as clients;
use stilra_journey::{BUTTON_LEFT, Control, Journey, Meta, Options};
use xwayland::{QUIET, click, lines, serve_for, serve_until, x_client};

const XWAYLAND_BUTTONS: Meta = Meta {
    name: "xwayland_buttons",
    risk: "middle and extra buttons pressed over a Wayland-native window never reach an \
           X11 raw-event listener, or left/right buttons leak to it",
    doc: "docs/usage/desktop.md#xwayland",
    paths: &[
        "packages/stilra-wm/main/src/xwayland.rs",
        "packages/stilra-wm/main/src/input",
        "packages/stilra-wm/input/src",
        "packages/stilra-wm/xwayland/src",
        "packages/stilra-wm/compose/src",
        "packages/stilra-wm/focus/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/seat-model/src",
        "packages/stilra-wm/input-base/src",
        "packages/stilra-wm/window-ops/src",
        "packages/stilra-wm/xwayland-ops/src",
        "packages/stilra-wm/input-ops/src",
        "packages/stilra-wm/state/src",
    ],
    replaces: "python journey xwayland_buttons.py step 'an X11 raw-event listener sees \
               side buttons pressed over a native window' (case xwayland-buttons; foot \
               replaced by an in-process test client, the app-rule start by a stand-in \
               thread)",
    ..Meta::DEFAULT
};

const XWAYLAND_BUTTONS_HOOK: Meta = Meta {
    name: "xwayland_buttons_hook",
    risk: "a window-less X11 hook does not start Xwayland or see buttons, or receives keys \
           without a rule under the default --xwayland-keys rules",
    doc: "docs/usage/desktop.md#xwayland",
    paths: &[
        "packages/stilra-wm/main/src/xwayland.rs",
        "packages/stilra-wm/main/src/input",
        "packages/stilra-wm/input/src",
        "packages/stilra-wm/xwayland/src",
        "packages/stilra-wm/compose/src",
        "packages/stilra-wm/focus/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/seat-model/src",
        "packages/stilra-wm/input-base/src",
        "packages/stilra-wm/window-ops/src",
        "packages/stilra-wm/xwayland-ops/src",
        "packages/stilra-wm/input-ops/src",
        "packages/stilra-wm/state/src",
    ],
    replaces: "python journey xwayland_buttons.py hook_only (case xwayland-buttons)",
    ..Meta::DEFAULT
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
    journey.until_mapped("native");
    journey.pointer_to(400, 500);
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

const XWAYLAND_WINE_FOCUS: Meta = Meta {
    name: "xwayland_wine_focus",
    risk: "first typed key and release vanish while a globally active X11 client takes focus",
    doc: "docs/usage/desktop.md#xwayland",
    paths: &[
        "libs/protocol/x11/src/requests.rs",
        "packages/stilra-wm/main/src/xwayland.rs",
        "packages/stilra-wm/xwayland/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/input-base/src",
        "packages/stilra-wm/xwayland-ops/src",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

fn xword(packet: &[u8; 32], offset: usize) -> u32 {
    u32::from_le_bytes(packet[offset..offset + 4].try_into().unwrap())
}

/// Wine's globally active ICCCM model: the WM may not set focus to the
/// top-level; the client eventually grants focus to a child of that window.
fn globally_active(
    mut x: stilra_fakes::x11::X,
    ready: std::sync::mpsc::Sender<u32>,
    grant: std::sync::mpsc::Receiver<()>,
    keys: std::sync::mpsc::Sender<[(u8, u8); 2]>,
) {
    let (parent, child, root) = (x.new_id(), x.new_id(), x.root);
    x.create_window(parent, root, (300, 200), 2, &[0xff_00_00])
        .unwrap();
    x.set_class(parent, "journey-wine-focus").unwrap();
    let hints = x.atom("WM_HINTS").unwrap();
    let protocols = x.atom("WM_PROTOCOLS").unwrap();
    let take_focus = x.atom("WM_TAKE_FOCUS").unwrap();
    let mut hint_words = [0; 36];
    hint_words[0] = 1; // InputHint present, input=False.
    x.property(parent, hints, hints, 32, &hint_words).unwrap();
    x.property(parent, protocols, 4, 32, &take_focus.to_le_bytes())
        .unwrap();
    x.create_window(child, parent, (150, 100), 2 | (1 << 11), &[0xff_00_00, 3])
        .unwrap();
    x.map(child).unwrap();
    x.map(parent).unwrap();

    let timestamp = loop {
        let event = x.read32().unwrap();
        assert_ne!(event[0], 0, "X11 error {}", event[1]);

        if event[0] & 0x7f == 33
            && xword(&event, 4) == parent
            && xword(&event, 8) == protocols
            && xword(&event, 12) == take_focus
        {
            break xword(&event, 16);
        }
    };

    // Fence the WM requests before telling the harness that the offer arrived.
    x.sync().unwrap();
    ready.send(timestamp).unwrap();

    if grant.recv().is_err() {
        return;
    }

    let mut body = child.to_le_bytes().to_vec();
    body.extend(timestamp.to_le_bytes());
    x.request(42, 0, &body).unwrap(); // SetInputFocus(child, offer timestamp).
    let mut received = [(0, 0); 2];

    for key in &mut received {
        loop {
            let event = x.read32().unwrap();
            assert_ne!(event[0], 0, "X11 error {}", event[1]);

            if matches!(event[0] & 0x7f, 2 | 3) {
                assert_eq!(xword(&event, 12), child, "key reached the focused child");
                *key = (event[0] & 0x7f, event[1]);
                break;
            }
        }
    }

    keys.send(received).unwrap();
}

#[test]
fn xwayland_wine_focus() {
    stilra_journey::run(&XWAYLAND_WINE_FOCUS, Options::default(), |journey| {
        let home = journey.home();
        let display = journey.listen_x11(&home);
        let (ready, offered) = std::sync::mpsc::channel();
        let (grant, accept) = std::sync::mpsc::channel();
        let (keys, received) = std::sync::mpsc::channel();
        x_client(&display, move |x| globally_active(x, ready, accept, keys));
        xwayland::shows(journey, "the globally active window", [255, 0, 0]);
        let mut timestamp = None;
        serve_until(journey, "WM_TAKE_FOCUS", |_| {
            timestamp = offered.try_recv().ok();
            timestamp.is_some()
        });
        assert_ne!(timestamp.unwrap(), 0, "ICCCM requires a real X timestamp");

        // The client is blocked on an explicit channel, not a sleep. Enter a
        // complete key pair while it has not yet accepted the focus offer.
        journey.key("a");
        journey.frames(1);
        grant.send(()).unwrap();
        let mut actual = None;
        serve_until(journey, "held key pair on X11 child", |_| {
            actual = received.try_recv().ok();
            actual.is_some()
        });
        assert_eq!(actual, Some([(2, 38), (3, 38)]));
    });
}

#[path = "xwayland/focus.rs"]
mod focus;

const XWAYLAND_FOCUS_RETRY: Meta = Meta {
    name: "xwayland_focus_retry",
    risk: "after an ignored focus offer or lost child focus a click cannot restore typing",
    paths: &[
        "packages/stilra-wm/main/src/input",
        "packages/stilra-wm/main/src/xwayland.rs",
        "packages/stilra-wm/xwayland/src",
        "packages/stilra-wm/compose/src",
        "packages/stilra-wm/focus/src",
        "packages/stilra-wm/input/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/seat-model/src",
        "packages/stilra-wm/input-base/src",
        "packages/stilra-wm/window-ops/src",
        "packages/stilra-wm/xwayland-ops/src",
        "packages/stilra-wm/input-ops/src",
        "packages/stilra-wm/state/src",
    ],
    ..XWAYLAND_WINE_FOCUS
};

#[test]
fn xwayland_focus_retry() {
    stilra_journey::run(&XWAYLAND_FOCUS_RETRY, Options::default(), focus::exercise);
}

stilra_journey::catalog!(
    XWAYLAND_BUTTONS,
    XWAYLAND_BUTTONS_HOOK,
    XWAYLAND_WINE_FOCUS,
    XWAYLAND_FOCUS_RETRY
);
