//! The focus mark of a window that changes tile leaves no stale pixels behind.
//!
//! The `handle` focus style draws a bar inside the window at its top edge, so
//! anything that moves a tile (animated float toggle, retile, workspace slide, edge
//! resize) must damage that strip too. Stale strips persist, so after each change
//! settles the frame holds exactly the focused window's bands of the focus colour:
//! one for the handle, two (top and bottom border) for the outline.

use stilra_journey::{
    BUTTON_RIGHT, Control, Frame, Journey, KEY_LEFTMETA, Meta, Options, Pixels, frame,
};

const WINDOW_HANDLE_DAMAGE: Meta = Meta {
    name: "window_handle_damage",
    risk: "a window that changes tile (float toggle, retile, workspace slide, resize, \
           also behind a blurred translucent window) leaves a stale strip of its focus \
           handle at its old top edge",
    doc: "docs/usage/desktop.md#focus-indicator",
    paths: &[
        "packages/stilra-wm/main/src/render",
        "packages/stilra-wm/main/src/state",
        "packages/stilra-wm/gpu/src",
        "packages/stilra-wm/gpu-model/src",
        "packages/stilra-wm/effects/src",
        "packages/stilra-wm/anim/src",
        "packages/stilra-wm/capture-ops/src",
        "packages/stilra-wm/color-ops/src",
        "packages/stilra-wm/commit/src",
        "packages/stilra-wm/commit-dmabuf/src",
        "packages/stilra-wm/commit-intake/src",
        "packages/stilra-wm/commit-model/src",
        "packages/stilra-wm/commit-pixels/src",
        "packages/stilra-wm/commit-shm/src",
        "packages/stilra-wm/compose/src",
        "packages/stilra-wm/focus/src",
        "packages/stilra-wm/gpu-frame/src",
        "packages/stilra-wm/gpu-paint/src",
        "packages/stilra-wm/gpu-scene/src",
        "packages/stilra-wm/hdr/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/render/src",
        "packages/stilra-wm/scanout-model/src",
        "packages/stilra-wm/scene/src",
        "packages/stilra-wm/state/src",
        "packages/stilra-wm/surface-model/src",
        "packages/stilra-wm/view-model/src",
        "packages/stilra-wm/window/src",
        "packages/stilra-wm/window-ops/src/overview.rs",
        "packages/stilra-wm/commit-apply/src",
        "packages/stilra-wm/testbed/src",
        "packages/stilra-wm/backend-loop/src",
        "packages/stilra-wm/core/api/src",
        "packages/stilra-wm/main/tests/unit/render",
        "packages/stilra-wm/window-ops/src",
    ],
    replaces: "python journey window_handle_damage.py handle style and glass resize (case \
               window-handle-damage; foot and alacritty replaced by in-process test clients)",
    ..Meta::DEFAULT
};

const WINDOW_OUTLINE_DAMAGE: Meta = Meta {
    name: "window_outline_damage",
    risk: "a window that changes tile (float toggle, retile, workspace slide, resize) \
           leaves stale copies of its focus outline behind",
    doc: "docs/usage/desktop.md#focus-indicator",
    paths: &[
        "packages/stilra-wm/main/src/render",
        "packages/stilra-wm/main/src/state",
        "packages/stilra-wm/gpu/src",
        "packages/stilra-wm/gpu-model/src",
        "packages/stilra-wm/effects/src",
        "packages/stilra-wm/anim/src",
        "packages/stilra-wm/capture-ops/src",
        "packages/stilra-wm/color-ops/src",
        "packages/stilra-wm/commit/src",
        "packages/stilra-wm/commit-dmabuf/src",
        "packages/stilra-wm/commit-intake/src",
        "packages/stilra-wm/commit-model/src",
        "packages/stilra-wm/commit-pixels/src",
        "packages/stilra-wm/commit-shm/src",
        "packages/stilra-wm/compose/src",
        "packages/stilra-wm/focus/src",
        "packages/stilra-wm/gpu-frame/src",
        "packages/stilra-wm/gpu-paint/src",
        "packages/stilra-wm/gpu-scene/src",
        "packages/stilra-wm/hdr/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/render/src",
        "packages/stilra-wm/scanout-model/src",
        "packages/stilra-wm/scene/src",
        "packages/stilra-wm/state/src",
        "packages/stilra-wm/surface-model/src",
        "packages/stilra-wm/view-model/src",
        "packages/stilra-wm/window/src",
        "packages/stilra-wm/window-ops/src/overview.rs",
        "packages/stilra-wm/commit-apply/src",
        "packages/stilra-wm/testbed/src",
        "packages/stilra-wm/backend-loop/src",
        "packages/stilra-wm/core/api/src",
        "packages/stilra-wm/main/tests/unit/render",
        "packages/stilra-wm/window-ops/src",
    ],
    replaces: "python journey window_handle_damage.py outline style (case \
               window-handle-damage; foot replaced by in-process test clients)",
    ..Meta::DEFAULT
};

const MARK: u32 = 0xfd13b7;
/// A mark stroke is a run of at least this many mark pixels in one row.
const LONG: usize = 24;
/// Gaps put every tile's top edge on screen, so stale handle strips remain visible.
const ANIMATED: &str = "focus-indicator = always\ntheme {\n outline-active = #fd13b7\n}\n\
    gaps {\n inner = 16\n outer = 16\n}\n\
    animations {\n enabled = yes\n open = off\n close = off\n focus = off\n \
    retile = linear 240ms\n workspace = linear 240ms\n}\n\
    layout equal {\n columns = 1 1\n}\nlayout uneven {\n columns = 1 3\n}\n";
const GLASS: &str = "app journey-glass {\n floating = yes\n opacity = 75%\n blur = 28\n}\n";
/// Pointer steps of an edge resize: inward first, then back out (Python's RESIZE).
const RESIZE: [(i32, i32); 19] = [
    (8, 8),
    (8, 8),
    (8, 8),
    (8, 8),
    (8, 8),
    (-4, -4),
    (-4, -4),
    (-4, -4),
    (-4, -4),
    (-4, -4),
    (20, 0),
    (20, 0),
    (20, 0),
    (-20, 10),
    (-20, 10),
    (-20, 10),
    (0, -10),
    (0, -10),
    (0, -10),
];

fn bands(frame: &Frame) -> Vec<[i32; 2]> {
    let full = [0, 0, frame.width as i32, frame.height as i32];
    frame::bands(&frame.rows_with_run(full, frame::rgb(MARK), 0, LONG))
}

/// Once the change settles, the frame holds only the focused window's bands.
fn settled(journey: &mut Journey, expected: usize, what: &str) {
    journey.until(&format!("{what} to settle"), |journey| {
        journey.animation().settled
    });
    journey.frames(1);
    let found = bands(&journey.frame());

    if found.len() != expected {
        journey.shot(&what.replace(' ', "-"));
    }

    assert_eq!(
        found.len(),
        expected,
        "{what}: mark bands {found:?}, expected {expected}"
    );
}

/// Super+t: floating is instant, tiling animates the tile into place.
fn toggle(journey: &mut Journey, expected: usize, step: &str) {
    journey.key("Super+t");
    settled(journey, expected, &format!("animated {step}"));
}

/// Super+right-drags corner `(x, y)` of the focused floating window through RESIZE.
fn resize(journey: &mut Journey, expected: usize, (mut x, mut y): (i32, i32)) {
    journey.send_key(KEY_LEFTMETA, true);
    journey.pointer_to(x, y);
    journey.button(BUTTON_RIGHT, true);

    for (dx, dy) in RESIZE {
        (x, y) = (x + dx, y + dy);
        journey.pointer_to(x, y);
        journey.frames(1);
    }

    journey.button(BUTTON_RIGHT, false);
    journey.send_key(KEY_LEFTMETA, false);
    settled(
        journey,
        expected,
        &format!("resize from corner near {x},{y}"),
    );
}

/// Both corners along the top of floating window `app_id`.
fn resize_corners(journey: &mut Journey, expected: usize, app_id: &str) {
    let before = journey.window(app_id).rect.expect("laid out");
    let [left, top, width, _] = before;

    for corner in [(left + 24, top + 24), (left + width - 24, top + 24)] {
        resize(journey, expected, corner);
    }

    let after = journey.window(app_id).rect.expect("laid out");
    assert_ne!(after, before, "the resizes changed {app_id}");
}

/// Float toggle, retile, workspace round trip and resize, as in the Python case.
fn scenarios(journey: &mut Journey, expected: usize) {
    let client = journey.add_client();
    journey
        .client(client)
        .create_window("journey-a", 0x30_40_50);
    journey.until("journey-a to map", |journey| !journey.windows().is_empty());
    settled(journey, expected, "the first window");

    for step in ["float", "tile", "float", "tile"] {
        toggle(journey, expected, step);
    }

    journey
        .client(client)
        .create_window("journey-b", 0x40_30_50);
    journey.until("journey-b to tile", |journey| journey.windows().len() == 2);

    for step in ["uneven", "equal", "uneven"] {
        journey.key("Super+Tab");
        settled(journey, expected, &format!("retile {step}"));
    }

    for digit in "2121".chars() {
        journey.key(&format!("Super+{digit}"));
        journey.until("the workspace slide to settle", |j| j.animation().settled);
    }

    settled(journey, expected, "workspace round trip");
    journey.key("Super+t");
    settled(journey, expected, "the float before resizing");
    resize_corners(journey, expected, "journey-b");
}

#[test]
fn window_handle_damage() {
    let config = format!("{ANIMATED}focus-indicator-style = handle\n{GLASS}");
    let options = Options {
        config,
        ..Options::default()
    };

    stilra_journey::run(&WINDOW_HANDLE_DAMAGE, options, |journey: &mut Journey| {
        scenarios(journey, 1);
        toggle(journey, 1, "return to tiled behind glass");
        // The layout moves behind fixed glass before we resize the glass itself.
        let glass = journey.add_client();
        journey
            .client(glass)
            .create_window("journey-glass", 0x60_70_80);
        journey.until("the glass window to float", |journey| {
            journey.window("journey-glass").floating
        });
        settled(journey, 1, "the glass window");

        let fixed = journey.window("journey-glass").rect.unwrap();
        let [x, y, w, h] = fixed;
        let before = journey.frame();
        journey.key("Super+Tab");
        settled(journey, 1, "changed tiles behind fixed glass");
        assert_eq!(journey.window("journey-glass").rect, Some(fixed));
        let after = journey.frame();
        let changed = (y + 8..y + h - 8).any(|row| {
            (x + 8..x + w - 8).any(|column| {
                let (x, y) = (column as usize, row as usize);
                before.rgb(x, y) != after.rgb(x, y)
            })
        });
        assert!(
            changed,
            "changing the background must update the glass interior"
        );
        resize_corners(journey, 1, "journey-glass");
    });
}

#[test]
fn window_outline_damage() {
    let config = format!("{ANIMATED}focus-indicator-style = outline\n");
    let options = Options {
        config,
        ..Options::default()
    };

    stilra_journey::run(&WINDOW_OUTLINE_DAMAGE, options, |journey| {
        scenarios(journey, 2)
    });
}

stilra_journey::catalog!(WINDOW_HANDLE_DAMAGE, WINDOW_OUTLINE_DAMAGE);
