//! Shared by the Xwayland journeys: real Xwayland from the dev shell, started by the
//! first X client as in a session; the X clients are the raw stand-ins of
//! `stilra-fakes`, run on threads of the case. Waits are on real time: Xwayland is a
//! process the virtual clock does not pace.

#![allow(dead_code, reason = "each case binary uses a subset of the helpers")]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use stilra_fakes::x11;
use stilra_journey::{Control, Frame, Input, Journey, Pixels, Rect};
use wm::testing::XDisplay;

/// X server replies and event deliveries are real-time; generous against a loaded host.
const LIMIT: Duration = Duration::from_secs(3);
/// After the expected state, how long a stray event has to show up.
pub const QUIET: Duration = Duration::from_millis(150);

/// Connects an X client to `display` on a thread; Xwayland starts on that connection.
pub fn x_client(display: &XDisplay, run: impl FnOnce(x11::X) + Send + 'static) {
    let (socket, number) = (display.socket.clone(), display.number);
    let auth = x11::cookie(
        &std::fs::read(&display.authority).expect("authority"),
        number,
    );
    std::thread::spawn(move || run(x11::X::connect(&socket, &auth).expect("X connect")));
}

/// Serves the compositor as wakeups arrive until `ready` holds; panics after [`LIMIT`].
pub fn serve_until(journey: &mut Journey, what: &str, mut ready: impl FnMut(&mut Journey) -> bool) {
    let start = Instant::now();

    while !ready(journey) {
        assert!(start.elapsed() < LIMIT, "waiting for {what}: timed out");
        journey.wait_external(Duration::from_millis(5));
        // Frame callbacks pace Xwayland (its cursor commits wait for one).
        journey.frames(1);
    }
}

pub fn serve_for(journey: &mut Journey, time: Duration) {
    let start = Instant::now();

    while start.elapsed() < time {
        journey.wait_external(Duration::from_millis(5));
        journey.frames(1);
    }
}

pub fn lines(log: &Path) -> Vec<String> {
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

pub fn click(journey: &mut Journey, code: u32) {
    for down in [true, false] {
        journey.input(Input::Button { code, down });
    }
}

pub fn point(journey: &mut Journey, (x, y): (i32, i32)) {
    journey.input(Input::PointerTo {
        x: f64::from(x),
        y: f64::from(y),
    });
}

/// A FIFO in the case home; the stand-ins end on its first byte.
pub fn fifo(journey: &Journey, name: &str) -> PathBuf {
    let path = journey.home().join(format!("{name}.fifo"));
    let status = std::process::Command::new("mkfifo")
        .arg(&path)
        .status()
        .expect("run mkfifo");
    assert!(status.success(), "mkfifo {}", path.display());

    path
}

/// Ends a stand-in waiting on `fifo` (opening blocks until the stand-in reads it).
pub fn release(fifo: &Path) {
    let fifo = fifo.to_path_buf();
    std::thread::spawn(move || std::fs::write(fifo, b"x"));
}

/// Bounding box `[x, y, w, h]` of the pixels exactly `color`.
pub fn bounds(frame: &Frame, color: [u8; 3]) -> Option<Rect> {
    let full = [0, 0, frame.width as i32, frame.height as i32];
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);

    for (x, y, _) in frame.pixels(full).filter(|&(_, _, pixel)| pixel == color) {
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    }

    (x1 >= x0).then(|| [x0, y0, x1 - x0 + 1, y1 - y0 + 1])
}

/// Serves until a frame shows `color`; returns its bounds.
pub fn shows(journey: &mut Journey, what: &str, color: [u8; 3]) -> Rect {
    let mut found = None;
    serve_until(journey, what, |journey| {
        journey.frames(1);
        found = bounds(&journey.frame(), color);
        found.is_some()
    });

    found.expect("bounds")
}
