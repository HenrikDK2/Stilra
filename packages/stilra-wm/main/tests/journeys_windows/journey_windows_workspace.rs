//! Switching workspaces with animations on never moves the windows: every frame of the
//! switch shows the tiled and the floating window where they were, or not at all. On
//! the frozen clock each frame of the 480 ms animation is stepped and checked.

use stilra_journey::{Control, Frame, Journey, Meta, Options, Pixels, Rect, frame};

const WINDOWS_WORKSPACE_SWITCH: Meta = Meta {
    name: "windows_workspace_switch",
    risk: "an animated workspace switch draws tiled or floating windows at another place \
           or size on any frame, or does not switch",
    doc: "docs/usage/display.md#animations",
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
    replaces: "python journey window_tiling.py workspace_switch_geometry (case windows; \
               foot replaced by in-process test clients)",
    ..Meta::DEFAULT
};

const ACTIVE: u32 = 0xfd_13_b7;
const INACTIVE: u32 = 0x23_b9_61;
/// The animation's frames at 60 Hz, and some to settle.
const FRAMES: usize = 480 * 60 / 1000 + 6;

/// Bounding box of the pixels exactly `color`.
fn bounds(shot: &Frame, color: u32) -> Option<Rect> {
    let full = [0, 0, shot.width as i32, shot.height as i32];
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    let color = frame::rgb(color);

    for (x, y, _) in shot.pixels(full).filter(|&(_, _, pixel)| pixel == color) {
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    }

    (x1 >= x0).then(|| [x0, y0, x1 - x0 + 1, y1 - y0 + 1])
}

/// (tiled window's inactive outline, floating window's active outline).
fn outlines(journey: &mut Journey) -> (Option<Rect>, Option<Rect>) {
    let shot = journey.frame();

    (bounds(&shot, INACTIVE), bounds(&shot, ACTIVE))
}

fn open(journey: &mut Journey, app_id: &str, color: u32) {
    let client = journey.add_client();
    journey.client(client).create_window(app_id, color);
    journey.until_mapped(app_id);
}

#[test]
fn windows_workspace_switch() {
    let options = Options {
        config: "focus-indicator = always\nfocus-indicator-style = outline\n\
                 animations {\n enabled = yes\n focus = off\n workspace = linear 480ms\n}\n\
                 theme {\n outline-active = #fd13b7\n outline-inactive = #23b961\n}\n"
            .into(),
        size: (640, 400),
        refresh: 60,
        ..Options::default()
    };

    stilra_journey::run(&WINDOWS_WORKSPACE_SWITCH, options, |journey| {
        open(journey, "tiled", 0x30_40_50);
        open(journey, "floating", 0x50_40_30);
        journey.key("Super+t");
        journey.until("the windows to settle", |j| j.animation().settled);
        journey.frames(1);
        let shown = outlines(journey);
        let (Some(tiled), Some(floating)) = shown else {
            panic!("both outlines show: {shown:?}");
        };

        assert!(
            floating[2] < tiled[2],
            "the focused window floats: {shown:?}"
        );
        let hidden = (None, None);

        for (key, before, after) in [("Super+2", shown, hidden), ("Super+1", hidden, shown)] {
            journey.key(key);
            let mut done = false;

            for _ in 0..FRAMES {
                journey.frames(1);
                let actual = outlines(journey);
                assert!(
                    actual == before || actual == after,
                    "{key} moved workspace windows: {actual:?}"
                );
                done = actual == after;
            }

            assert!(done, "{key} did not switch workspace");
        }
    });
}

stilra_journey::catalog!(WINDOWS_WORKSPACE_SWITCH);
