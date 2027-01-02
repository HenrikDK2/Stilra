//! Frames for display hardware that cannot scan out the renderer's images (lavapipe on
//! a real card): Vulkan composes, the frame's damage is read back, and each of the two
//! dumb buffers copies its own damage from that readback. The emulated buffers pad
//! every row past the frame width, so the copy must honour the pitch.
//!
//! The pointer is drawn into the frame (`set_frames_cursor`: a sprite no cursor plane
//! takes, as an oversized cursor on KMS) by Vulkan's display pass, not by the CPU.

use std::time::{Duration, Instant};
use stilra_journey::{Journey, Meta, Options, capture};

const DUMB_BUFFER: Meta = Meta {
    name: "dumb_buffer",
    risk: "an output without scanout of Vulkan images (lavapipe on a real card) falls \
           back to composing on the CPU, shows a stale or misplaced region after a \
           partial frame, ignores the buffer pitch, copies the whole frame for a small \
           change, or loses the pointer sprite no plane takes",
    doc: "docs/usage/display.md",
    paths: &[
        "packages/stilra-wm/main/src/render/gpu",
        "packages/stilra-wm/gpu-frame/src",
        "packages/stilra-wm/backend-display/src",
        "packages/stilra-wm/backend-loop/src",
        "packages/stilra-wm/backend-kms/src",
        "packages/stilra-wm/main/src/backend/kms",
        "packages/stilra-wm/boot/src",
        "packages/stilra-wm/kms",
        "packages/stilra-wm/kms-heads",
        "packages/stilra-wm/kms-plan",
        "packages/stilra-wm/kms-scanout",
        "packages/stilra-wm/kms-timing",
        "libs/platform/sys-vulkan/src/vk",
        "libs/platform/sys-vulkan-canvas/src",
        "libs/platform/sys-vulkan-resources/src",
        "libs/platform/sys-vulkan-frame/src",
        "libs/platform/sys-vulkan-commit/src",
        "libs/platform/sys-vulkan-effects/src",
        "libs/platform/sys-vulkan-hdr/src",
        "libs/platform/sys-vulkan-ffi/src",
        "libs/platform/sys-vulkan-device/src",
        "libs/platform/sys-vulkan-memory/src",
        "libs/platform/sys-vulkan-pipelines/src",
        "libs/platform/sys-vulkan-import/src",
        "packages/stilra-wm/gpu/src",
        "packages/stilra-wm/gpu-model/src",
        "packages/stilra-wm/effects/src",
        "packages/stilra-wm/commit-dmabuf/src",
        "packages/stilra-wm/commit-intake/src",
        "packages/stilra-wm/commit-pixels/src",
        "packages/stilra-wm/commit-shm/src",
        "packages/stilra-wm/compose/src",
        "packages/stilra-wm/gpu-paint/src",
        "packages/stilra-wm/gpu-scene/src",
        "packages/stilra-wm/input/src",
        "packages/stilra-wm/render/src",
        "packages/stilra-wm/scanout-model/src",
        "packages/stilra-wm/testbed/src",
        "packages/stilra-wm/main/tests/unit/render/gpu",
        "packages/stilra-wm/state/src",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

const SIZE: (i32, i32) = (480, 320);
/// Shapes the default pointer may take in the session theme.
const SHAPE: &[&str] = &["default", "left_ptr"];

fn options(size: (i32, i32)) -> Options {
    Options {
        size,
        ..Options::default()
    }
}

/// Pixels whose colour differs between the dumb buffer and the Vulkan frame.
fn mismatches(journey: &mut Journey) -> Vec<String> {
    let dumb = journey.dumb_frame();
    let gpu = journey.frame();
    let mut off = Vec::new();

    for y in 0..gpu.height {
        for x in 0..gpu.width {
            if dumb.rgb(x, y) != gpu.rgb(x, y) {
                off.push(format!(
                    "({x}, {y}): {:?} vs {:?}",
                    dumb.rgb(x, y),
                    gpu.rgb(x, y)
                ));
            }
        }
    }

    off
}

fn assert_equal(journey: &mut Journey, what: &str) {
    assert!(
        journey.composed_on_gpu(),
        "{what}: composed on the CPU, not Vulkan"
    );
    let off = mismatches(journey);
    assert!(
        off.is_empty(),
        "{what}: the dumb buffer differs from the Vulkan frame in {} pixels, first {:?}",
        off.len(),
        &off[..off.len().min(6)]
    );
}

/// Whether the theme's default sprite shows its opaque colours with its hotspot at
/// `(x, y)` of the dumb buffer.
fn sprite_at(journey: &Journey, (x, y): (i32, i32)) -> bool {
    let frame = journey.dumb_frame();
    let sprites = capture::sprites(SHAPE);
    assert!(!sprites.is_empty(), "the theme has none of {SHAPE:?}");

    sprites.iter().any(|sprite| {
        sprite.opaque.len() > 20
            && sprite.opaque.iter().all(|&(dx, dy, rgb)| {
                let (px, py) = ((x + dx) as usize, (y + dy) as usize);
                let got = frame.rgb(px, py);
                got.iter().zip(rgb).all(|(&a, b)| a.abs_diff(b) <= 1)
            })
    })
}

fn point(journey: &mut Journey, (x, y): (i32, i32)) {
    journey.pointer_to(x, y);
    journey.frames(2);
}

#[test]
fn dumb_buffer() {
    stilra_journey::run(&DUMB_BUFFER, options(SIZE), |journey| {
        let client = journey.add_client();
        journey.client(client).create_window("dumb", 0x20_60_c0);
        journey.until_quiet(Duration::from_millis(100));
        journey.set_frames_cursor(true);
        journey.dumb_buffers(true);
        point(journey, (150, 120));
        let full = (SIZE.0 * SIZE.1) as u64;

        assert_eq!(
            journey.dumb_copied(),
            full,
            "the first dumb frame copies the whole output"
        );
        assert_equal(journey, "first frame");
        assert!(
            sprite_at(journey, (150, 120)),
            "the pointer sprite drawn by Vulkan"
        );

        // Two moves land in both buffers: each copies what it missed, nothing more.
        for (step, at) in [(160, 130), (172, 141)].into_iter().enumerate() {
            point(journey, at);
            let copied = journey.dumb_copied();
            assert!(
                copied > 0 && copied * 10 < full,
                "move {step}: {copied} of {full} pixels copied for a pointer move"
            );
            assert_equal(journey, &format!("after move {step}"));
            assert!(sprite_at(journey, at), "move {step}: the sprite at {at:?}");
        }

        journey.dumb_buffers(false);
        journey.set_frames_cursor(false);
    });
}

/// Full-frame readback and copy into a dumb buffer at `size`: prints the cost per
/// frame (the copy alone, and the whole frame).
fn cost(size: (i32, i32)) {
    stilra_journey::run(&DUMB_BUFFER, options(size), |journey| {
        let client = journey.add_client();
        journey.client(client).create_window("dumb", 0x20_60_c0);
        journey.until_quiet(Duration::from_millis(100));
        assert!(journey.composed_on_gpu(), "the frame composed on Vulkan");
        let rounds = 4;
        let mut copy = Duration::ZERO;
        let start = Instant::now();

        for _ in 0..rounds {
            journey.dumb_buffers(true);
            journey.frames(2);
            assert_eq!(journey.dumb_copied(), (size.0 * size.1) as u64);
            copy += journey.dumb_copy_time();
        }

        let (frame, copy) = (start.elapsed() / rounds, copy / rounds);
        eprintln!(
            "dumb-buffer {}x{}: CPU copy {copy:?} per full frame; whole frame {frame:?} \
             (compose, readback, copy)",
            size.0, size.1
        );
        assert_equal(journey, "full frame");
        journey.dumb_buffers(false);
    });
}

#[test]
fn dumb_buffer_cost_1080p() {
    cost((1920, 1080));
}

#[test]
fn dumb_buffer_cost_4k() {
    cost((3840, 2160));
}
