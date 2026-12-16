//! What the X11 clipboard bridge refuses: an X11 client may read or set the clipboard only
//! while it has focus and the session is unlocked, so a background X11 client cannot sniff
//! or replace what the user copied. Same stand-ins as `journey_xwayland_clipboard.rs`.

use crate::journey_xwayland_clipboard::PATHS;
use crate::xwayland;

use stilra_journey::{Meta, Options};
use xwayland::clipboard::{Owner, Paster, WAYLAND_TEXT, X_TEXT, focus_native, native, pasted};

#[expect(dead_code, reason = "only the session lock of the portal peer is used")]
#[path = "../journeys_display/capture_requirements/client.rs"]
mod portal;

const BACKGROUND_SET: Meta = Meta {
    name: "xwayland_clipboard_background_set",
    risk: "an X11 client without focus replaces the clipboard a Wayland client pastes",
    doc: "docs/usage/desktop.md#xwayland",
    paths: PATHS,
    replaces: "none (X11 clipboard bridge had no case)",
    ..Meta::DEFAULT
};

const BACKGROUND_READ: Meta = Meta {
    name: "xwayland_clipboard_background_read",
    risk: "an X11 client without focus reads text copied in a Wayland client",
    doc: "docs/usage/desktop.md#xwayland",
    paths: PATHS,
    replaces: "none (X11 clipboard bridge had no case)",
    ..Meta::DEFAULT
};

const LOCKED: Meta = Meta {
    name: "xwayland_clipboard_locked",
    risk: "while the session is locked an X11 client reads the clipboard or replaces it",
    doc: "docs/usage/desktop.md#xwayland",
    paths: PATHS,
    replaces: "none (X11 clipboard bridge had no case)",
    ..Meta::DEFAULT
};

#[test]
fn xwayland_clipboard_background_set() {
    stilra_journey::run(&BACKGROUND_SET, Options::default(), |journey| {
        let client = native(journey);
        let home = journey.home();
        let display = journey.listen_x11(&home);
        let owner = Owner::start(journey, &display, X_TEXT);
        focus_native(journey);

        owner.copy(journey);
        assert!(
            !journey.client(client).has_selection(),
            "a background X11 copy reached the Wayland clipboard"
        );
    });
}

#[test]
fn xwayland_clipboard_background_read() {
    stilra_journey::run(&BACKGROUND_READ, Options::default(), |journey| {
        let client = native(journey);
        let home = journey.home();
        let display = journey.listen_x11(&home);
        let paster = Paster::start(journey, &display);
        focus_native(journey);
        journey.client(client).copy(WAYLAND_TEXT);
        xwayland::serve_for(journey, xwayland::QUIET);

        assert_eq!(paster.paste(journey), "refused");
    });
}

#[test]
fn xwayland_clipboard_locked() {
    stilra_journey::run(&LOCKED, Options::default(), |journey| {
        let client = native(journey);
        let home = journey.home();
        let display = journey.listen_x11(&home);
        let owner = Owner::start(journey, &display, X_TEXT);
        let paster = Paster::start(journey, &display);
        focus_native(journey);
        journey.client(client).copy(WAYLAND_TEXT);
        xwayland::serve_for(journey, xwayland::QUIET);
        paster.focus(journey);

        let mut peer = portal::Portal::open(journey);
        let lock = peer.lock(journey);
        assert_eq!(paster.paste(journey), "refused");
        owner.copy(journey);
        lock.unlock_and_destroy();
        peer.settle(journey);

        // The Wayland copy survives the lock; the X11 copy made while locked never landed.
        focus_native(journey);
        assert_eq!(pasted(journey, client), WAYLAND_TEXT.as_bytes());
    });
}

stilra_journey::catalog!(BACKGROUND_SET, BACKGROUND_READ, LOCKED);
