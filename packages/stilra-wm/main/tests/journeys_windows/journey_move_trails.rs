//! Super+drag a focused floating window: no frame keeps a trail of old border edges.

use stilra_journey::{
    BUTTON_LEFT, Control, Frame, Journey, KEY_LEFTMETA, Meta, Options, Pixels, frame,
};

const MOVE_TRAILS: Meta = Meta {
    name: "move_trails",
    risk: "a moved window leaves stale copies of its focus outline (trails) because the \
           compositor does not repaint the area it vacated",
    doc: "docs/usage/desktop.md#focus-indicator",
    paths: &[
        "packages/stilra-wm/main/src",
        "packages/stilra-wm/boot/src",
        "packages/stilra-wm/surface-proto/src",
        "packages/stilra-wm/selection/src",
        "packages/stilra-wm/core/src",
        "packages/stilra-wm/desktop-model/src",
        "packages/stilra-wm/core/api/src",
        "packages/stilra-wm/settings/src",
        "packages/stilra-wm/anim/src",
        "packages/stilra-wm/capture-model/src",
        "packages/stilra-wm/capture-ops/src",
        "packages/stilra-wm/capture-window/src",
        "packages/stilra-wm/color-ops/src",
        "packages/stilra-wm/commit/src",
        "packages/stilra-wm/commit-dmabuf/src",
        "packages/stilra-wm/commit-intake/src",
        "packages/stilra-wm/commit-model/src",
        "packages/stilra-wm/commit-pixels/src",
        "packages/stilra-wm/commit-shm/src",
        "packages/stilra-wm/compose/src",
        "packages/stilra-wm/diagnostics-model/src",
        "packages/stilra-wm/focus/src",
        "packages/stilra-wm/gpu-frame/src",
        "packages/stilra-wm/gpu-model/src",
        "packages/stilra-wm/gpu-paint/src",
        "packages/stilra-wm/gpu-scene/src",
        "packages/stilra-wm/hdr/src",
        "packages/stilra-wm/idle/src",
        "packages/stilra-wm/input/src",
        "packages/stilra-wm/kms/src",
        "packages/stilra-wm/kms-heads/src",
        "packages/stilra-wm/kms-scanout/src",
        "packages/stilra-wm/kms-timing/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/ops-base/src",
        "packages/stilra-wm/output/src",
        "packages/stilra-wm/profile-glue/src",
        "packages/stilra-wm/profile-report/src/compositor",
        "packages/stilra-wm/render/src",
        "packages/stilra-wm/scanout-model/src",
        "packages/stilra-wm/scene/src",
        "packages/stilra-wm/seat-model/src",
        "packages/stilra-wm/session/src",
        "packages/stilra-wm/shell-model/src",
        "packages/stilra-wm/state/src",
        "packages/stilra-wm/surface-model/src",
        "packages/stilra-wm/view-model/src",
        "packages/stilra-wm/window/src",
        "packages/stilra-wm/capture-proto/src",
        "packages/stilra-wm/dispatch-base/src",
        "packages/stilra-wm/backend-display/src",
        "packages/stilra-wm/backend-loop/src",
        "packages/stilra-wm/lifecycle/src",
        "packages/stilra-wm/backend-kms/src",
        "packages/stilra-wm/commit-apply/src",
        "packages/stilra-wm/input-base/src",
        "packages/stilra-wm/proto-base/src",
        "packages/stilra-wm/shell-proto/src",
        "packages/stilra-wm/testbed/src",
        "packages/stilra-wm/window-ops/src",
        "packages/stilra-wm/xwayland-ops/src",
        "packages/stilra-wm/dnd/src",
        "packages/stilra-wm/input-ops/src",
        "packages/stilra-wm/journey/src/testing",
    ],
    replaces: "python journey window_move_trails.py scene (case window-move-trails, SDR \
               outline drag; foot replaced by an in-process test client)",
    ..Meta::DEFAULT
};

/// The outline in the active colour marks focus; `always` keeps it shown from the
/// start, so the baseline needs no modifier timing.
const CONFIG: &str = "focus-indicator = always\nfocus-indicator-style = outline\n\
                      theme {\n outline-active = #fd13b7\n}\n";
const OUTLINE: u32 = 0xfd13b7;
const CLIENT: u32 = 0x30_40_50;
/// A border stroke is a run of at least this many outline pixels in one row.
const LONG: usize = 24;

/// `(dx, dy)` per move: down, up, diagonal, each slow then fast (window_move_trails.py).
fn steps() -> Vec<(i32, i32)> {
    let mut steps = vec![(0, 6); 8];
    steps.extend([(0, -6); 8]);
    steps.extend([(5, 5); 8]);
    steps.extend([(0, 40); 4]);
    steps.extend([(0, -40); 4]);
    steps.extend([(60, 40); 3]);

    steps
}

/// Bands of adjacent rows that hold an outline stroke.
fn bands(frame: &Frame) -> Vec<[i32; 2]> {
    let full = [0, 0, frame.width as i32, frame.height as i32];
    frame::bands(&frame.rows_with_run(full, frame::rgb(OUTLINE), 0, LONG))
}

#[test]
fn move_trails() {
    let options = Options {
        config: CONFIG.into(),
        ..Options::default()
    };

    stilra_journey::run(&MOVE_TRAILS, options, |journey: &mut Journey| {
        let client = journey.add_client();
        journey.client(client).create_window("trails", CLIENT);
        journey.until("the window to map", |journey| !journey.windows().is_empty());
        journey.key("Super+t");
        journey.until("Super+T to float the window", |journey| {
            journey.window("trails").floating
        });
        journey.frames(2);

        let expected = bands(&journey.frame()).len();
        assert!(
            expected >= 2,
            "the focus outline is not visible before the drag"
        );

        let [left, top, width, height] = journey.window("trails").rect.expect("laid out");
        let (mut x, mut y) = (left + width / 2, top + height / 2);
        journey.send_key(KEY_LEFTMETA, true);
        journey.pointer_to(x, y);
        journey.button(BUTTON_LEFT, true);
        let mut stale = Vec::new();

        for (dx, dy) in steps() {
            (x, y) = (x + dx, y + dy);
            journey.pointer_to(x, y);
            journey.frames(1);
            let found = bands(&journey.frame());

            if found.len() > expected {
                stale.push(found);
            }
        }

        journey.button(BUTTON_LEFT, false);
        journey.send_key(KEY_LEFTMETA, false);
        journey.frames(2);
        let moved = journey.window("trails").rect.expect("laid out");
        let delta = steps()
            .iter()
            .fold([0, 0], |[x, y], (dx, dy)| [x + dx, y + dy]);
        assert_eq!(
            [moved[0] - left, moved[1] - top],
            delta,
            "the window followed the pointer"
        );
        assert!(
            stale.is_empty(),
            "frames kept stale outline bands: {:?}",
            &stale[..stale.len().min(3)]
        );
    });
}

stilra_journey::catalog!(MOVE_TRAILS);
