//! The clipboard clients of the `xwayland_clipboard` journeys: a native window and the
//! X11 stand-ins of `stilra_fakes::x11_clipboard`, each focused by a click as a user would.

use super::{QUIET, click, fifo, lines, release, serve_for, serve_until, shows, x_client};

use std::io::Read;
use std::path::PathBuf;
use stilra_fakes::x11_clipboard as clipboard;
use stilra_journey::testing::{ClientId, XDisplay};
use stilra_journey::{BUTTON_LEFT, Control, Journey};

/// Text with multibyte characters and a newline, to catch re-encoding and truncation.
pub const X_TEXT: &str = "x11-text ä€\nsecond line";
pub const WAYLAND_TEXT: &str = "wl-text ö€\nsecond line";

const NATIVE: [u8; 3] = [0x20, 0x40, 0x60];
const OWNER: [u8; 3] = [0, 255, 0];
const PASTER: [u8; 3] = [0, 0, 255];

fn rgb(color: [u8; 3]) -> u32 {
    u32::from_be_bytes([0, color[0], color[1], color[2]])
}

/// Clicks the middle of the window drawn in `color`, then lets focus settle.
fn focus(journey: &mut Journey, what: &str, color: [u8; 3]) {
    let [x, y, w, h] = shows(journey, what, color);
    let (x, y) = (x + w / 2, y + h / 2);
    journey.pointer_to(f64::from(x), f64::from(y));
    click(journey, BUTTON_LEFT);
    // Focus follows the click on the compositor's next turn, and a Wayland copy made
    // before it lands is dropped as coming from an unfocused client: wait for the
    // topmost Wayland window under the pointer (X11 windows are not listed) to hold it.
    serve_until(journey, "the click to focus its window", |journey| {
        let under = journey.windows().into_iter().rev().find(|window| {
            window.drawn.is_some_and(|[wx, wy, ww, wh]| {
                (wx..wx + ww).contains(&x) && (wy..wy + wh).contains(&y)
            })
        });

        under.is_none_or(|window| journey.focused() == Some(window.id))
    });
    serve_for(journey, QUIET);
}

/// A mapped Wayland window; returns its client.
pub fn native(journey: &mut Journey) -> ClientId {
    let client = journey.add_client();
    journey.client(client).create_window("native", rgb(NATIVE));
    journey.until_mapped("native");

    client
}

pub fn focus_native(journey: &mut Journey) {
    focus(journey, "the native window", NATIVE);
}

/// An X11 clipboard owner of `text`; it copies on [`Owner::copy`].
pub struct Owner {
    copy: PathBuf,
    exit: PathBuf,
    log: PathBuf,
}

impl Owner {
    pub fn start(journey: &mut Journey, display: &XDisplay, text: &str) -> Self {
        let owner = Self {
            copy: fifo(journey, "x11-owner-copy"),
            exit: fifo(journey, "x11-owner-exit"),
            log: journey.home().join("x11-owner.log"),
        };
        let (copy, exit, log, text) = (
            owner.copy.clone(),
            owner.exit.clone(),
            owner.log.clone(),
            text.to_owned(),
        );
        x_client(display, move |x| {
            let paths = clipboard::Owner {
                copy: &copy,
                exit: &exit,
                log: &log,
            };
            let _ = clipboard::own(x, "journey-x11-owner", rgb(OWNER), &paths, &text);
        });
        serve_until(journey, "the X11 owner to be ready", |_| {
            lines(&owner.log)
                .first()
                .is_some_and(|line| line == "ready")
        });

        owner
    }

    pub fn focus(&self, journey: &mut Journey) {
        focus(journey, "the X11 owner window", OWNER);
    }

    /// The owner takes CLIPBOARD, as a user's copy in it would.
    pub fn copy(&self, journey: &mut Journey) {
        release(&self.copy);
        serve_until(journey, "the X11 owner to copy", |_| {
            lines(&self.log).iter().any(|line| line == "owned")
        });
        serve_for(journey, QUIET);
    }

    pub fn exit(&self) {
        release(&self.exit);
    }
}

/// An X11 paste client; it asks once on [`Paster::paste`].
pub struct Paster {
    ask: PathBuf,
    log: PathBuf,
}

impl Paster {
    pub fn start(journey: &mut Journey, display: &XDisplay) -> Self {
        let paster = Self {
            ask: fifo(journey, "x11-paste"),
            log: journey.home().join("x11-paste.log"),
        };
        let (ask, log) = (paster.ask.clone(), paster.log.clone());
        x_client(display, move |x| {
            let _ = clipboard::paste(x, "journey-x11-paste", rgb(PASTER), &ask, &log);
        });
        serve_until(journey, "the X11 paste client to be ready", |_| {
            lines(&paster.log)
                .first()
                .is_some_and(|line| line == "ready")
        });
        // The compositor focuses a window when it maps, later than the client's own
        // "ready": a focus click made before that is overtaken, and a copy by the
        // clicked client is then dropped as coming from an unfocused one.
        shows(journey, "the X11 paste window", PASTER);

        paster
    }

    pub fn focus(&self, journey: &mut Journey) {
        focus(journey, "the X11 paste window", PASTER);
    }

    /// The answer to one paste: `pasted TEXT`, `refused` or `timeout`.
    pub fn paste(&self, journey: &mut Journey) -> String {
        release(&self.ask);
        serve_until(journey, "the X11 paste to finish", |_| {
            lines(&self.log).len() >= 2
        });

        // The log is line based; the text has a newline, so join the tail.
        lines(&self.log)[1..].join("\n")
    }
}

/// The Wayland client's paste, read to EOF while the compositor is served.
pub fn pasted(journey: &mut Journey, client: ClientId) -> Vec<u8> {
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
