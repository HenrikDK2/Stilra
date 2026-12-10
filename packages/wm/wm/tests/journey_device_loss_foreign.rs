//! A window whose client does not repaint keeps its content through a device loss.

use stilra_journey::compositor::{Painter, shows};
use stilra_journey::{Clock, Control, Journey, Meta, Options};

const DEVICE_LOSS_FOREIGN: Meta = Meta {
    name: "device_loss_foreign",
    risk: "a window held only as a GPU texture goes blank when the Vulkan device is lost, \
           because its client does not repaint and the compositor does not read the image \
           back from the buffer the client last committed",
    doc: "docs/behavior/behavior-backends.md#renderer-selection-and-recovery",
    paths: &["packages/wm/wm/src/render/gpu", "packages/wm/wm/src/state"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/device_loss_foreign.py (case device-loss-foreign; wm-bench \
               surface step replaced by stilra_journey::compositor::Painter, \
               WM_TEST_DEVICE_LOST by the fixture's testing-feature hook)",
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
            let content = journey.window("idle").content.expect("laid out");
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
            assert!(!journey.vulkan(), "composition fell back to software");
            let commits = painter.commits();

            journey.key("Super+1");
            journey.frames(2);
            painter.settle(journey);
            journey.frames(2);
            assert_eq!(painter.commits(), commits, "the painter drew nothing new");
            let frame = journey.frame();
            let shown = shows(&frame, content, 1, TOLERANCE);

            if shown < SHOWN {
                journey.shot("after-loss");
            }

            assert!(
                shown >= SHOWN,
                "the idle window lost its content with the device: {shown:.3} of it shows"
            );
        },
    );
}

stilra_journey::catalog!(DEVICE_LOSS_FOREIGN);
