//! The clipboard bridge between X11 and Wayland clients: text copied in one is pasted
//! byte-for-byte in the other, and the offer ends with its owner. Real Xwayland; the X11
//! clients are the raw stand-ins of `stilra-fakes`; see `xwayland/mod.rs`.

mod xwayland;

use std::io::Read;
use std::path::PathBuf;
use stilra_fakes::x11_clipboard as clipboard;
use stilra_journey::{BUTTON_LEFT, Clock, Control, Journey, Meta, Options};
use xwayland::{QUIET, click, fifo, lines, point, release, serve_for, serve_until, x_client};

const PATHS: &[&str] = &[
    "packages/wm/wm-xwayland/src",
    "packages/wm/wm/src/xwayland",
    "packages/wm/wm/src/handlers/selection",
    "libs/support/fakes/src/x11_clipboard.rs",
];

const X_TO_WAYLAND: Meta = Meta {
    name: "xwayland_clipboard_x11_to_wayland",
    risk: "text copied in an X11 client is not offered to the focused Wayland client, or \
           arrives altered when it pastes",
    doc: "docs/behavior/behavior-windowing.md#xwayland",
    paths: PATHS,
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "none (X11 clipboard bridge had no case)",
};

const WAYLAND_TO_X: Meta = Meta {
    name: "xwayland_clipboard_wayland_to_x11",
    risk: "text copied in a Wayland client is refused or altered when an X11 client pastes \
           it",
    doc: "docs/behavior/behavior-windowing.md#xwayland",
    paths: PATHS,
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "none (X11 clipboard bridge had no case)",
};

const OWNER_EXIT: Meta = Meta {
    name: "xwayland_clipboard_owner_exit",
    risk: "an X11 selection owner that exits leaves a stale offer to Wayland clients, or \
           wedges the bridge so later copies no longer paste",
    doc: "docs/behavior/behavior-windowing.md#xwayland",
    paths: PATHS,
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "none (X11 clipboard bridge had no case)",
};

/// Text with multibyte characters and a newline, to catch re-encoding and truncation.
const X_TEXT: &str = "x11-text ä€\nsecond line";
const WAYLAND_TEXT: &str = "wl-text ö€\nsecond line";

/// A focused Wayland client; returns its id.
fn focused_client(journey: &mut Journey) -> wm::testing::ClientId {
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

    client
}

/// An X11 owner of CLIPBOARD holding `text`; returns its exit FIFO.
fn owner(journey: &mut Journey, name: &str, text: &str) -> PathBuf {
    let home = journey.home();
    let display = journey.listen_x11(&home);
    let (exit, log) = (fifo(journey, name), home.join(format!("{name}.log")));
    let (path, out, label, text) = (
        exit.clone(),
        log.clone(),
        format!("journey-{name}"),
        text.to_owned(),
    );
    x_client(&display, move |x| {
        let _ = clipboard::own(x, &label, &path, &out, &text);
    });
    serve_until(journey, "the X11 owner to be ready", |_| {
        lines(&log).first().is_some_and(|line| line == "ready")
    });

    exit
}

/// An X11 paste client that asks on the first byte of the returned FIFO; its log path too.
fn paster(journey: &mut Journey, name: &str) -> (PathBuf, PathBuf) {
    let home = journey.home();
    let display = journey.listen_x11(&home);
    let (ask, log) = (fifo(journey, name), home.join(format!("{name}.log")));
    let (path, out, label) = (ask.clone(), log.clone(), format!("journey-{name}"));
    x_client(&display, move |x| {
        let _ = clipboard::paste(x, &label, &path, &out);
    });
    serve_until(journey, "the X11 paste client to be ready", |_| {
        lines(&log).first().is_some_and(|line| line == "ready")
    });

    (ask, log)
}

/// The Wayland client's paste, read to EOF while the compositor is served.
fn pasted(journey: &mut Journey, client: wm::testing::ClientId) -> Vec<u8> {
    let mut reader = journey
        .client(client)
        .paste()
        .expect("an offered selection");
    let mut bytes = Vec::new();
    let mut done = false;
    serve_until(journey, "the pasted text to arrive", |_| {
        let mut chunk = [0u8; 4096];

        while !done {
            match reader.read(&mut chunk) {
                Ok(0) => done = true,
                Ok(n) => bytes.extend_from_slice(&chunk[..n]),
                Err(_) => break,
            }
        }

        done
    });

    bytes
}

#[test]
fn xwayland_clipboard_x11_to_wayland() {
    stilra_journey::run(&X_TO_WAYLAND, Options::default(), |journey| {
        let client = focused_client(journey);
        assert!(!journey.client(client).has_selection());
        owner(journey, "x11-owner", X_TEXT);
        serve_until(journey, "the X11 text to be offered", |j| {
            j.client(client).has_selection()
        });

        assert_eq!(pasted(journey, client), X_TEXT.as_bytes());
    });
}

#[test]
fn xwayland_clipboard_wayland_to_x11() {
    stilra_journey::run(&WAYLAND_TO_X, Options::default(), |journey| {
        let client = focused_client(journey);
        let (ask, log) = paster(journey, "x11-paste");
        journey.client(client).copy(WAYLAND_TEXT);
        serve_for(journey, QUIET);
        release(&ask);
        serve_until(journey, "the X11 paste to finish", |_| {
            lines(&log).len() >= 2
        });

        // The log is line based; the text has a newline, so compare the joined tail.
        let logged = lines(&log)[1..].join("\n");
        assert_eq!(logged, format!("pasted {WAYLAND_TEXT}"));
    });
}

#[test]
fn xwayland_clipboard_owner_exit() {
    stilra_journey::run(&OWNER_EXIT, Options::default(), |journey| {
        let client = focused_client(journey);
        let exit = owner(journey, "x11-owner", X_TEXT);
        serve_until(journey, "the X11 text to be offered", |j| {
            j.client(client).has_selection()
        });

        release(&exit);
        serve_until(journey, "the offer to end with its owner", |j| {
            !j.client(client).has_selection()
        });

        // The bridge still works afterwards: a Wayland copy reaches a new X11 paste.
        let (ask, log) = paster(journey, "x11-paste");
        journey.client(client).copy(WAYLAND_TEXT);
        serve_for(journey, QUIET);
        release(&ask);
        serve_until(journey, "the X11 paste to finish", |_| {
            lines(&log).len() >= 2
        });
        assert_eq!(
            lines(&log)[1..].join("\n"),
            format!("pasted {WAYLAND_TEXT}")
        );
    });
}

stilra_journey::catalog!(X_TO_WAYLAND, WAYLAND_TO_X, OWNER_EXIT);
