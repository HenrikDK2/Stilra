//! X11 windows present through Xwayland: their cursors become the pointer, their pixels
//! show without a render node (shm, no DRI3), and a glamor Xwayland that fails to start
//! is restarted once on shm for the first client. Real Xwayland; see `xwayland/mod.rs`.

use crate::xwayland;

use stilra_fakes::x11_clients as clients;
use stilra_journey::testing::Sprite;
use stilra_journey::{Journey, Meta, Options, Pixels, frame};
use xwayland::{fifo, release, serve_until, shows, x_client};

const XWAYLAND_CURSOR: Meta = Meta {
    name: "xwayland_cursor",
    risk: "an X11 window's glyph cursor never becomes the pointer, the arrow stays over \
           its hand2 child, or a window without a cursor shows the X server's cursor \
           instead of the themed arrow",
    doc: "docs/usage/desktop.md#xwayland",
    paths: &[
        "packages/stilra-wm/main/src/xwayland.rs",
        "packages/stilra-wm/main/src/handlers/seat",
        "packages/stilra-wm/xwayland/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/seat-model/src",
        "packages/stilra-wm/shell-model/src",
        "packages/stilra-wm/input-base/src",
        "packages/stilra-wm/input-ops/src/pointer_gestures.rs",
        "packages/stilra-wm/proto-base/src",
        "packages/stilra-wm/xwayland-ops/src",
        "packages/stilra-wm/lifecycle/src",
    ],
    replaces: "python journey xwayland_cursor.py (case xwayland-cursor; the grim cursor \
               capture replaced by the compositor's pointer image)",
    ..Meta::DEFAULT
};

const XWAYLAND_DRI3: Meta = Meta {
    name: "xwayland_dri3",
    risk: "an X11 window presents no pixels, or Xwayland advertises DRI3 without a render \
           node (or hides it with one)",
    doc: "docs/usage/desktop.md#xwayland",
    paths: &[
        "packages/stilra-wm/main/src/xwayland.rs",
        "packages/stilra-wm/xwayland/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/input-base/src",
        "packages/stilra-wm/xwayland-ops/src",
    ],
    replaces: "python journey xwayland_dri3.py xwayland_dri3 (case xwayland-dri3)",
    ..Meta::DEFAULT
};

const XWAYLAND_GLAMOR_FALLBACK: Meta = Meta {
    name: "xwayland_glamor_fallback",
    risk: "a glamor Xwayland that fails to start drops the first X11 client instead of \
           restarting once with -shm",
    doc: "docs/usage/desktop.md#xwayland",
    paths: &[
        "packages/stilra-wm/main/src/xwayland.rs",
        "packages/stilra-wm/xwayland/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/input-base/src",
        "packages/stilra-wm/xwayland-ops/src",
    ],
    replaces: "python journey xwayland_dri3.py xwayland_glamor_fallback (case \
               xwayland-glamor-fallback; the PATH stand-in replaced by the fixture's \
               glamor stub, the same script)",
    ..Meta::DEFAULT
};

const RED: u32 = 0xff_00_00;
const WHITE: u32 = 0xff_ff_ff;
const GREEN: u32 = 0x00_ff_00;
const BLUE: u32 = 0x00_00_ff;

fn sprite_until(journey: &mut Journey, what: &str, want: impl Fn(&Sprite) -> bool) -> Sprite {
    serve_until(journey, what, |journey| want(&journey.sprite()));

    journey.sprite()
}

#[test]
fn xwayland_cursor() {
    stilra_journey::run(&XWAYLAND_CURSOR, Options::default(), |journey| {
        let themed = journey.sprite();
        let home = journey.home();
        let display = journey.listen_x11(&home);
        let queue = fifo(journey, "x11-cursor");
        let path = queue.clone();
        x_client(&display, move |x| {
            let _ = clients::cursor(x, "journey-x11-cursor", &path, false);
        });

        let [x, y, w, h] = shows(journey, "the red hand2 child", frame::rgb(RED));
        let inside = (x + w / 2, y + h / 2);
        let outside = (x + w + w / 2, inside.1);
        let shot = journey.frame();
        let white = [outside.0, outside.1, 1, 1];
        assert!(
            shot.uniform(white, frame::rgb(WHITE), 0),
            "white parent beside"
        );

        journey.pointer_to(outside.0, outside.1);
        let arrow = sprite_until(journey, "the X arrow", |s| s.client && s.ink > 40);
        journey.pointer_to(inside.0, inside.1);
        let hand = sprite_until(journey, "the hand2 glyph", |s| {
            s.client && s.ink > 40 && s.pixels != arrow.pixels
        });
        assert_ne!(
            hand.ink, arrow.ink,
            "hand2 is another picture than the arrow"
        );
        journey.pointer_to(outside.0, outside.1);
        sprite_until(journey, "the arrow again", |s| *s == arrow);
        release(&queue);

        // A window that sets no cursor shows the themed arrow, not the X server's "X".
        let queue = fifo(journey, "x11-bare");
        let path = queue.clone();
        x_client(&display, move |x| {
            let _ = clients::cursor(x, "journey-x11-bare", &path, true);
        });
        let [x, y, w, h] = shows(journey, "the green bare window", frame::rgb(GREEN));
        journey.pointer_to(x + w / 2, y + h / 2);
        sprite_until(journey, "the themed arrow", |s| s.pixels == themed.pixels);
        release(&queue);
    });
}

/// Runs the blue DRI3 stand-in; returns what it reports.
fn present(journey: &mut Journey, name: &str) -> String {
    let home = journey.home();
    let display = journey.listen_x11(&home);
    let queue = fifo(journey, name);
    let result = home.join(format!("{name}.result"));
    let (path, out, label) = (queue.clone(), result.clone(), format!("journey-{name}"));
    x_client(&display, move |x| {
        let _ = clients::dri3(x, &label, &path, &out);
    });
    shows(journey, "the X11 window's blue pixels", frame::rgb(BLUE));
    let mut got = String::new();
    serve_until(journey, "the DRI3 report", |_| {
        got = std::fs::read_to_string(&result).unwrap_or_default();
        got.ends_with('\n')
    });
    release(&queue);

    got.trim().to_owned()
}

#[test]
fn xwayland_dri3() {
    stilra_journey::run(&XWAYLAND_DRI3, Options::default(), |journey| {
        let node = std::path::Path::new("/dev/dri/renderD128").exists();
        let got = present(journey, "x11-dri3");
        assert_eq!(
            got,
            format!("dri3={}", u8::from(node)),
            "render node: {node}"
        );
    });
}

#[test]
fn xwayland_glamor_fallback() {
    stilra_journey::run(&XWAYLAND_GLAMOR_FALLBACK, Options::default(), |journey| {
        let stub = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/journeys_xwayland/xwayland/glamor_fake/Xwayland"
        );
        let stub = std::path::Path::new(stub);
        journey.force_glamor(stub);
        assert_eq!(present(journey, "x11-glamor-fallback"), "dri3=0");
        let argv = std::fs::read_to_string(journey.home().join("xwayland-argv")).unwrap();
        let starts: Vec<_> = argv.lines().collect();
        assert_eq!(starts.len(), 2, "{starts:?}");
        let shm = |start: &str| start.split(' ').any(|arg| arg == "-shm");
        assert!(!shm(starts[0]) && shm(starts[1]), "{starts:?}");
    });
}

stilra_journey::catalog!(XWAYLAND_CURSOR, XWAYLAND_DRI3, XWAYLAND_GLAMOR_FALLBACK);
