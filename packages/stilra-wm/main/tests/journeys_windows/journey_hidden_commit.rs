//! A frame committed while its window's workspace is hidden shows when it returns.

use stilra_journey::compositor::{Painter, shows};
use stilra_journey::{Control, Journey, Meta, Options};

const HIDDEN_COMMIT: Meta = Meta {
    name: "hidden_commit",
    risk: "a window held only as a GPU texture drops the frame it commits while its \
           workspace is hidden, so the workspace returns showing the frame from before",
    doc: "docs/usage/display.md#updates-and-app-buffers",
    paths: &[
        "packages/stilra-wm/main/src/render/gpu",
        "packages/stilra-wm/gpu-frame/src",
        "packages/stilra-wm/main/src/state",
        "packages/stilra-wm/gpu/src",
        "packages/stilra-wm/gpu-model/src",
        "packages/stilra-wm/effects/src",
        "packages/stilra-wm/capture-ops/src",
        "packages/stilra-wm/commit-dmabuf/src",
        "packages/stilra-wm/commit-intake/src",
        "packages/stilra-wm/commit-model/src",
        "packages/stilra-wm/commit-pixels/src",
        "packages/stilra-wm/commit-shm/src",
        "packages/stilra-wm/compose/src",
        "packages/stilra-wm/focus/src",
        "packages/stilra-wm/gpu-paint/src",
        "packages/stilra-wm/gpu-scene/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/render/src",
        "packages/stilra-wm/state/src",
        "packages/stilra-wm/surface-model/src",
        "packages/stilra-wm/view-model/src",
        "packages/stilra-wm/window/src",
        "packages/stilra-wm/testbed/src",
        "packages/stilra-wm/backend-loop/src",
        "packages/stilra-wm/window-ops/src/discard_image.rs",
    ],
    replaces: "python journey hidden_commit.py (case hidden-commit; wm-bench surface step \
               replaced by the in-process stilra_journey::compositor::Painter)",
    ..Meta::DEFAULT
};

/// Share of the window's middle that must show the expected pattern.
const SHOWN: f64 = 0.99;
/// Per-channel slack for the pattern: exact on lavapipe, one step for rounding.
const TOLERANCE: u8 = 2;

#[test]
fn hidden_commit() {
    stilra_journey::run(
        &HIDDEN_COMMIT,
        Options::default(),
        |journey: &mut Journey| {
            // A neighbour tile: a window alone on the output would be a direct-scanout
            // candidate, which keeps its buffer instead of a texture.
            let neighbour = journey.add_client();
            journey
                .client(neighbour)
                .create_window("neighbour", 0x30_40_50);
            let mut painter = Painter::open(journey, "hidden", 0);
            let content = journey.content("hidden");
            // A second visible frame: once a frame uploaded the first, the window is held
            // as a texture only, and this commit goes straight to the texture.
            painter.paint(journey, 1);
            painter.until(journey, "the second frame to show", |journey, _| {
                shows(&journey.frame(), content, 1, TOLERANCE) >= SHOWN
            });

            journey.key("Super+2");
            journey.frames(2);
            assert_eq!(journey.workspace(), 1, "Super+2 switched to workspace two");
            assert!(
                journey.window("hidden").rect.is_none(),
                "the window is hidden"
            );
            // A hidden surface waits up to a second for a frame callback: the buffer release
            // says the commit applied.
            painter.paint(journey, 2);
            painter.until(journey, "the hidden commit to apply", |_, painter| {
                painter.released() >= painter.commits() - 1
            });
            // Workspace two draws while the commit waits: a window opens there.
            journey
                .client(neighbour)
                .create_window("visible", 0x50_40_30);
            journey.until("a window to open on workspace two", |journey| {
                journey.window("visible").rect.is_some()
            });
            journey.frames(2);

            journey.key("Super+1");
            journey.frames(2);
            let frame = journey.frame();
            let new = shows(&frame, content, 2, TOLERANCE);
            let old = shows(&frame, content, 1, TOLERANCE);

            if new < SHOWN {
                journey.shot("returned");
            }

            assert!(
                new >= SHOWN,
                "the frame committed while hidden does not show: {new:.3} of the window shows \
             it, {old:.3} the frame from before"
            );
        },
    );
}

stilra_journey::catalog!(HIDDEN_COMMIT);
