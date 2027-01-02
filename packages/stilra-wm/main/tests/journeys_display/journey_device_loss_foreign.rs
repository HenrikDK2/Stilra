//! A window whose client does not repaint keeps its content through a device loss.
//! Vulkan composes throughout: the renderer is rebuilt on lavapipe at once (no CPU
//! frame while the GPU backs off) and returns to the GPU when the retry reopens it.

use std::time::Duration;
use stilra_journey::compositor::{Painter, shows};
use stilra_journey::{Control, Journey, Meta, Options};

const DEVICE_LOSS_FOREIGN: Meta = Meta {
    name: "device_loss_foreign",
    risk: "a window held only as a GPU texture goes blank when the Vulkan device is lost, \
           because its client does not repaint and the compositor does not read the image \
           back from the buffer the client last committed",
    doc: "docs/usage/display.md#renderer-selection-and-recovery",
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
        "packages/stilra-wm/main/tests/unit/render/gpu",
    ],
    replaces: "python journey device_loss_foreign.py (case device-loss-foreign; wm-bench \
               surface step replaced by stilra_journey::compositor::Painter, \
               WM_TEST_DEVICE_LOST by the fixture's testing-feature hook)",
    ..Meta::DEFAULT
};

const DEVICE_LOSS_DRAWN_ONCE: Meta = Meta {
    name: "device_loss_drawn_once",
    risk: "a window whose client drew once and destroyed its buffer turns black when the \
           Vulkan device is lost, because only repainted windows kept a way to restore it",
    doc: "docs/usage/display.md#renderer-selection-and-recovery",
    paths: &[
        "packages/stilra-wm/main/src/render/gpu",
        "packages/stilra-wm/gpu-frame/src",
        "packages/stilra-wm/main/src/state",
        "packages/stilra-wm/capture-ops/src",
        "packages/stilra-wm/commit-dmabuf/src",
        "packages/stilra-wm/commit-intake/src",
        "packages/stilra-wm/commit-model/src",
        "packages/stilra-wm/commit-pixels/src",
        "packages/stilra-wm/commit-shm/src",
        "packages/stilra-wm/compose/src",
        "packages/stilra-wm/focus/src",
        "packages/stilra-wm/gpu-model/src",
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
        "packages/stilra-wm/main/tests/unit/render/gpu",
    ],
    ..Meta::DEFAULT
};

const DEVICE_LOSS_NO_LAVAPIPE: Meta = Meta {
    name: "device_loss_no_lavapipe",
    risk: "a GPU reset ends the session, and with it every open program, where Mesa's \
           software driver is not installed",
    doc: "docs/usage/display.md#renderer-selection-and-recovery",
    paths: &[
        "packages/stilra-wm/main/src/render/gpu",
        "packages/stilra-wm/gpu-frame/src",
        "packages/stilra-wm/gpu/src",
        "packages/stilra-wm/gpu-model/src",
        "packages/stilra-wm/commit-dmabuf/src",
        "packages/stilra-wm/commit-intake/src",
        "packages/stilra-wm/commit-pixels/src",
        "packages/stilra-wm/commit-shm/src",
        "packages/stilra-wm/compose/src",
        "packages/stilra-wm/gpu-paint/src",
        "packages/stilra-wm/gpu-scene/src",
        "packages/stilra-wm/render/src",
        "packages/stilra-wm/testbed/src",
        "packages/stilra-wm/main/tests/unit/render/gpu",
        "packages/stilra-wm/state/src",
    ],
    ..Meta::DEFAULT
};

/// Share of the window's middle that must show the pattern.
const SHOWN: f64 = 0.99;
/// Per-channel slack: software and Vulkan composition may round differently.
const TOLERANCE: u8 = 2;

#[test]
fn device_loss_foreign() {
    stilra_journey::run(
        &DEVICE_LOSS_FOREIGN,
        Options::default(),
        |journey: &mut Journey| {
            // A neighbour tile keeps the window off direct scanout, so it is textured.
            let neighbour = journey.add_client();
            journey
                .client(neighbour)
                .create_window("neighbour", 0x30_40_50);
            // The second frame lands in a texture only; after it the painter, like any
            // client with nothing new to show, answers configures without drawing.
            let mut painter = Painter::open(journey, "idle", 0);
            let content = journey.content("idle");
            painter.paint(journey, 1);
            painter.until(journey, "the idle window to show", |journey, _| {
                shows(&journey.frame(), content, 1, TOLERANCE) >= SHOWN
            });
            assert!(journey.vulkan(), "composition starts on Vulkan");

            // Leaving the workspace composes frames: the first submit fails.
            journey.lose_device_on_next_submit();
            journey.key("Super+2");
            painter.until(journey, "the device loss to strike", |journey, _| {
                !journey.device_loss_pending()
            });
            journey.frames(2);
            assert!(
                journey.vulkan(),
                "the renderer was rebuilt on Vulkan at once"
            );
            assert!(
                journey.gpu_fallback(),
                "on the lavapipe fallback until the retry"
            );
            assert!(
                journey.composed_on_gpu(),
                "frames after the loss compose on Vulkan"
            );
            let commits = painter.commits();

            journey.key("Super+1");
            // The re-import of the lost pixels may finish on a worker thread: wait on
            // its wakeup rather than reading the next frame.
            painter.until(
                journey,
                "the idle window to show its content after the device loss",
                |journey, _| shows(&journey.frame(), content, 1, TOLERANCE) >= SHOWN,
            );
            painter.settle(journey);
            assert_eq!(painter.commits(), commits, "the painter drew nothing new");
            assert!(journey.composed_on_gpu(), "the fallback composes on Vulkan");

            // The retry (5 s) reopens the GPU; the window keeps its content again.
            journey.advance(Duration::from_secs(6));
            assert!(!journey.gpu_fallback(), "the retry returned to the GPU");
            painter.until(
                journey,
                "the idle window to show its content back on the GPU",
                |journey, _| shows(&journey.frame(), content, 1, TOLERANCE) >= SHOWN,
            );
            assert!(
                journey.vulkan() && journey.composed_on_gpu(),
                "back on Vulkan"
            );
            painter.settle(journey);
            assert_eq!(painter.commits(), commits, "the painter drew nothing new");
        },
    );
}

#[test]
fn device_loss_no_lavapipe() {
    stilra_journey::run(
        &DEVICE_LOSS_NO_LAVAPIPE,
        Options::default(),
        |journey: &mut Journey| {
            let client = journey.add_client();
            journey.client(client).create_window("window", 0x30_40_50);
            journey.until_mapped("window");
            let before = journey.frame();
            journey.without_lavapipe();
            journey.lose_device_on_next_submit();
            journey.key("Super+2");
            journey.until("the device loss to strike", |j| !j.device_loss_pending());
            journey.frames(2);
            assert!(journey.vulkan(), "the GPU opened again at once");
            assert!(!journey.gpu_fallback());

            journey.key("Super+1");
            journey.until_frame("the window to show again", |frame| {
                let all = [0, 0, frame.width as i32, frame.height as i32];
                stilra_journey::frame::max_difference(frame, &before, all) <= 2
            });
        },
    );
}

#[test]
fn device_loss_drawn_once() {
    stilra_journey::run(
        &DEVICE_LOSS_DRAWN_ONCE,
        Options::default(),
        |journey: &mut Journey| {
            let neighbour = journey.add_client();
            journey
                .client(neighbour)
                .create_window("neighbour", 0x30_40_50);
            // The tile keeps its size from here on, so the painter never draws again.
            let mut painter = Painter::open(journey, "idle", 2);
            let content = journey.content("idle");
            painter.until(journey, "the idle window to show", |journey, _| {
                shows(&journey.frame(), content, 2, TOLERANCE) >= SHOWN
            });
            painter.settle(journey);
            let commits = painter.commits();

            journey.lose_device_on_next_submit();
            journey.key("Super+2");
            painter.until(journey, "the device loss to strike", |journey, _| {
                !journey.device_loss_pending()
            });
            journey.key("Super+1");
            painter.until(
                journey,
                "the idle window to show its content after the device loss",
                |journey, _| shows(&journey.frame(), content, 2, TOLERANCE) >= SHOWN,
            );
            assert_eq!(painter.commits(), commits, "the painter drew nothing new");
        },
    );
}

stilra_journey::catalog!(DEVICE_LOSS_FOREIGN, DEVICE_LOSS_DRAWN_ONCE);
