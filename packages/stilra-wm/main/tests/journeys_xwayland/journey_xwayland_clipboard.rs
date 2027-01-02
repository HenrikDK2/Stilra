//! The clipboard bridge between X11 and Wayland clients, the way a user drives it: copy in
//! the focused client, click the other one, paste there. Text arrives byte-for-byte and the
//! offer ends with its owner. Real Xwayland; the X11 clients are the raw stand-ins of
//! `stilra-fakes`; see `xwayland/clipboard.rs`. What the bridge refuses is in
//! `journey_xwayland_clipboard_policy.rs`.

use crate::xwayland;

use stilra_journey::{Meta, Options};
use xwayland::clipboard::{Owner, Paster, WAYLAND_TEXT, X_TEXT, focus_native, native, pasted};

pub const PATHS: &[&str] = &[
    "packages/stilra-wm/xwayland/src",
    "packages/stilra-wm/main/src/xwayland.rs",
    "packages/stilra-wm/selection/src",
    "packages/stilra-wm/dnd/src/data_device.rs",
    "packages/stilra-wm/xwayland-ops/src",
    "libs/support/fakes/src/x11_clipboard.rs",
];

const X_TO_WAYLAND: Meta = Meta {
    name: "xwayland_clipboard_x11_to_wayland",
    risk: "text copied in the focused X11 client is not offered to a Wayland client once it \
           takes focus, or arrives altered when it pastes",
    doc: "docs/usage/desktop.md#xwayland",
    paths: PATHS,
    replaces: "none (X11 clipboard bridge had no case)",
    ..Meta::DEFAULT
};

const WAYLAND_TO_X: Meta = Meta {
    name: "xwayland_clipboard_wayland_to_x11",
    risk: "text copied in a Wayland client is refused or altered when a focused X11 client \
           pastes it",
    doc: "docs/usage/desktop.md#xwayland",
    paths: PATHS,
    replaces: "none (X11 clipboard bridge had no case)",
    ..Meta::DEFAULT
};

const OWNER_EXIT: Meta = Meta {
    name: "xwayland_clipboard_owner_exit",
    risk: "an X11 selection owner that exits leaves a stale offer to Wayland clients, or \
           wedges the bridge so later copies no longer paste",
    doc: "docs/usage/desktop.md#xwayland",
    paths: PATHS,
    replaces: "none (X11 clipboard bridge had no case)",
    ..Meta::DEFAULT
};

const LONG_TEXT: Meta = Meta {
    name: "xwayland_clipboard_long_text",
    risk: "text over the size of one X11 request is refused or cut when it is copied between \
           an X11 and a Wayland client",
    doc: "docs/usage/desktop.md#xwayland",
    paths: PATHS,
    replaces: "none",
    ..Meta::DEFAULT
};

/// More than two parts, with no two parts alike.
fn long_text() -> String {
    use std::fmt::Write;

    (0..80_000).fold(String::new(), |mut text, line| {
        let _ = writeln!(text, "{line:07}");
        text
    })
}

#[test]
fn xwayland_clipboard_long_text() {
    stilra_journey::run(&LONG_TEXT, Options::default(), |journey| {
        let client = native(journey);
        let home = journey.home();
        let display = journey.listen_x11(&home);
        let paster = Paster::start(journey, &display);
        focus_native(journey);
        let text = long_text();
        journey.client(client).copy(&text);
        xwayland::serve_for(journey, xwayland::QUIET);
        paster.focus(journey);
        let long = stilra_fakes::x11_clipboard::long(text.as_bytes());
        assert_eq!(paster.paste(journey), format!("pasted {long}"));

        let owner = Owner::start(journey, &display, &text);
        owner.focus(journey);
        owner.copy(journey);
        focus_native(journey);
        xwayland::serve_until(journey, "the X11 text to be offered", |j| {
            j.client(client).has_selection()
        });
        assert!(
            pasted(journey, client) == text.as_bytes(),
            "the text is cut"
        );
    });
}

#[test]
fn xwayland_clipboard_x11_to_wayland() {
    stilra_journey::run(&X_TO_WAYLAND, Options::default(), |journey| {
        let client = native(journey);
        let home = journey.home();
        let display = journey.listen_x11(&home);
        let owner = Owner::start(journey, &display, X_TEXT);
        owner.focus(journey);
        owner.copy(journey);
        assert!(!journey.client(client).has_selection());

        focus_native(journey);
        xwayland::serve_until(journey, "the X11 text to be offered", |j| {
            j.client(client).has_selection()
        });
        assert_eq!(pasted(journey, client), X_TEXT.as_bytes());
    });
}

#[test]
fn xwayland_clipboard_wayland_to_x11() {
    stilra_journey::run(&WAYLAND_TO_X, Options::default(), |journey| {
        let client = native(journey);
        let home = journey.home();
        let display = journey.listen_x11(&home);
        let paster = Paster::start(journey, &display);
        focus_native(journey);
        journey.client(client).copy(WAYLAND_TEXT);
        xwayland::serve_for(journey, xwayland::QUIET);

        paster.focus(journey);
        assert_eq!(paster.paste(journey), format!("pasted {WAYLAND_TEXT}"));
    });
}

#[test]
fn xwayland_clipboard_owner_exit() {
    stilra_journey::run(&OWNER_EXIT, Options::default(), |journey| {
        let client = native(journey);
        let home = journey.home();
        let display = journey.listen_x11(&home);
        let owner = Owner::start(journey, &display, X_TEXT);
        owner.focus(journey);
        owner.copy(journey);
        focus_native(journey);
        xwayland::serve_until(journey, "the X11 text to be offered", |j| {
            j.client(client).has_selection()
        });

        owner.exit();
        xwayland::serve_until(journey, "the offer to end with its owner", |j| {
            !j.client(client).has_selection()
        });

        // The bridge still works afterwards: a Wayland copy reaches a new X11 paste.
        let paster = Paster::start(journey, &display);
        focus_native(journey);
        journey.client(client).copy(WAYLAND_TEXT);
        xwayland::serve_for(journey, xwayland::QUIET);
        paster.focus(journey);
        assert_eq!(paster.paste(journey), format!("pasted {WAYLAND_TEXT}"));
    });
}

stilra_journey::catalog!(X_TO_WAYLAND, WAYLAND_TO_X, OWNER_EXIT, LONG_TEXT);
