//! X clients can declare a fixed window before map or change the preferred
//! size and role after a first configure. Check the actual X window pixels.

use crate::xwayland;

use std::sync::mpsc;
use stilra_fakes::x11::X;
use stilra_journey::{Control, Journey, Meta, Options, frame};
use xwayland::{bounds, serve_until, x_client};

const XWAYLAND_SIZING: Meta = Meta {
    name: "xwayland_sizing",
    risk: "fixed launchers and late X11 dialogs expand to a tile or keep a stale size",
    doc: "docs/usage/desktop.md#floating",
    paths: &[
        "libs/protocol/x11/src/wm",
        "packages/stilra-wm/xwayland/src",
        "packages/stilra-wm/main/src/xwayland.rs",
        "packages/stilra-wm/window-ops/src/window.rs",
        "packages/stilra-wm/commit-apply/src/window.rs",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/input-base/src",
        "packages/stilra-wm/xwayland-ops/src",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

const RED: u32 = 0xff_00_00;
const BLUE: u32 = 0x00_00_ff;
const GREEN: u32 = 0x00_ff_00;

fn normal_hints(x: &mut X, window: u32, width: u32, height: u32, flags: u32) {
    let hints = x.atom("WM_NORMAL_HINTS").unwrap();
    let size = x.atom("WM_SIZE_HINTS").unwrap();
    let mut words = [0_u32; 18];
    words[0] = flags;
    words[5..9].copy_from_slice(&[width, height, width, height]);
    x.property(
        window,
        hints,
        size,
        32,
        &words.map(u32::to_le_bytes).concat(),
    )
    .unwrap();
}

fn client(mut x: X, next: mpsc::Receiver<()>) {
    let window = x.new_id();
    x.create_window(window, x.root, (242, 180), 2, &[RED])
        .unwrap();
    x.set_class(window, "sample-launcher").unwrap();
    normal_hints(&mut x, window, 242, 180, 48); // PMinSize | PMaxSize
    x.map(window).unwrap();
    if next.recv().is_err() {
        return;
    }
    normal_hints(&mut x, window, 198, 254, 48);
    if next.recv().is_err() {
        return;
    }

    let tool = x.new_id();
    x.create_window(tool, x.root, (184, 132), 2, &[BLUE])
        .unwrap();
    x.set_class(tool, "editor").unwrap();
    normal_hints(&mut x, tool, 184, 132, 16); // only PMinSize
    x.map(tool).unwrap();
    if next.recv().is_err() {
        return;
    }
    let kind = x.atom("_NET_WM_WINDOW_TYPE").unwrap();
    let utility = x.atom("_NET_WM_WINDOW_TYPE_UTILITY").unwrap();
    x.property(tool, kind, 4, 32, &utility.to_le_bytes())
        .unwrap();
    if next.recv().is_err() {
        return;
    }

    let login = x.new_id();
    x.create_window(login, x.root, (220, 172), 2, &[GREEN])
        .unwrap();
    x.set_class(login, "login.exe").unwrap();
    let motif = x.atom("_MOTIF_WM_HINTS").unwrap();
    // Functions present, move and close allowed, no resize.
    x.property(
        login,
        motif,
        motif,
        32,
        &[1_u32, 36, 0, 0, 0].map(u32::to_le_bytes).concat(),
    )
    .unwrap();
    x.map(login).unwrap();
    let _ = next.recv();
}

fn centered(journey: &mut Journey, color: u32, width: i32, height: i32) {
    let expected = [320 - width / 2, 240 - height / 2, width, height];
    serve_until(journey, &format!("client {color:x} at {expected:?}"), |j| {
        bounds(&j.frame(), frame::rgb(color)) == Some(expected)
    });
}

#[test]
fn xwayland_sizing() {
    let options = Options {
        size: (640, 480),
        ..Options::default()
    };
    stilra_journey::run(&XWAYLAND_SIZING, options, |journey| {
        let home = journey.home();
        let display = journey.listen_x11(&home);
        let (next, requests) = mpsc::channel();
        x_client(&display, move |x| client(x, requests));
        serve_until(journey, "launcher map", |j| !j.x_windows().is_empty());
        centered(journey, RED, 242, 180);
        next.send(()).unwrap();
        centered(journey, RED, 198, 254);
        next.send(()).unwrap();
        serve_until(journey, "minimum alone should tile", |j| {
            bounds(&j.frame(), frame::rgb(BLUE)).is_some_and(|[_, _, w, h]| w > 280 && h > 300)
        });
        next.send(()).unwrap();
        centered(journey, BLUE, 184, 132);
        next.send(()).unwrap();
        centered(journey, GREEN, 220, 172);
    });
}

const XWAYLAND_LATE_HINTS: Meta = Meta {
    name: "xwayland_late_hints",
    risk: "late size hints ignore a new class rule or steal the transient's keyboard",
    doc: "docs/usage/desktop.md#floating",
    paths: &[
        "packages/stilra-wm/main/src/state",
        "packages/stilra-wm/main/src/xwayland.rs",
        "packages/stilra-wm/xwayland/src",
        "packages/stilra-wm/capture-ops/src",
        "packages/stilra-wm/commit-intake/src",
        "packages/stilra-wm/commit-model/src",
        "packages/stilra-wm/focus/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/state/src",
        "packages/stilra-wm/surface-model/src",
        "packages/stilra-wm/view-model/src",
        "packages/stilra-wm/window/src",
        "packages/stilra-wm/input-base/src",
        "packages/stilra-wm/xwayland-ops/src",
        "packages/stilra-wm/backend-loop/src",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

fn transient_client(mut x: X, next: mpsc::Receiver<()>) {
    let parent = x.new_id();
    x.create_window(parent, x.root, (242, 180), 2, &[RED])
        .unwrap();
    x.set_class(parent, "editor").unwrap();
    x.map(parent).unwrap();
    if next.recv().is_err() {
        return;
    }
    let child = x.new_id();
    x.create_window(child, x.root, (110, 82), 2, &[GREEN])
        .unwrap();
    let transient = x.atom("WM_TRANSIENT_FOR").unwrap();
    x.property(child, transient, 33, 32, &parent.to_le_bytes())
        .unwrap();
    x.map(child).unwrap();
    for (class, width) in [("explicit-tile", 220), ("utility", 242), ("utility", 208)] {
        if next.recv().is_err() {
            return;
        }
        x.set_class(parent, class).unwrap();
        normal_hints(&mut x, parent, width, 180, 48);
    }
    let _ = next.recv();
}

#[test]
fn xwayland_late_hints() {
    let options = Options {
        size: (640, 480),
        config: "app explicit-tile {\n floating = no\n}\n".into(),
        ..Options::default()
    };
    stilra_journey::run(&XWAYLAND_LATE_HINTS, options, |journey| {
        let home = journey.home();
        let display = journey.listen_x11(&home);
        let (next, requests) = mpsc::channel();
        x_client(&display, move |x| transient_client(x, requests));
        serve_until(journey, "focused editor", |j| j.focused().is_some());
        let editor = journey.focused();
        next.send(()).unwrap();
        serve_until(journey, "focused child", |j| {
            j.focused().is_some() && j.focused() != editor
        });
        let child = journey.focused();
        next.send(()).unwrap();
        serve_until(journey, "new class", |j| {
            j.x_windows()
                .iter()
                .any(|(class, _, _)| class.as_deref() == Some("explicit-tile"))
        });
        xwayland::serve_for(journey, xwayland::QUIET);
        assert!(bounds(&journey.frame(), frame::rgb(RED)).is_some_and(|[_, _, w, _]| w > 300));
        for width in [242, 208] {
            next.send(()).unwrap();
            centered(journey, RED, width, 180);
            assert_eq!(journey.focused(), child, "parent hint stole keyboard");
        }
    });
}

stilra_journey::catalog!(XWAYLAND_SIZING, XWAYLAND_LATE_HINTS);
