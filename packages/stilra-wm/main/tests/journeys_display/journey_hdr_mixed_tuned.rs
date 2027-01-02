//! One HDR and one SDR output side by side, with SDR tuning (brightness and night
//! light) or under the dim veil: Vulkan composes every frame, the SDR output shows
//! tuned or veiled codes, a frame capture the plain scene, and the capture leaves the
//! shown frame unchanged.

use stilra_journey::{Control, Desktop, Journey, Meta, Options, hdr, hdr::Codes};

const HDR_MIXED_TUNED: Meta = Meta {
    name: "hdr_mixed_tuned",
    risk: "SDR tuning beside an HDR output, or a capture under the veil: the SDR output \
           untuned or tuned twice, tuning or veil leaking into captures, the capture \
           changing the display, or the veil missing from it",
    doc: "docs/usage/display.md#hdr",
    paths: &[
        "packages/stilra-wm/main/src/render",
        "packages/stilra-wm/main/src/output",
        "packages/stilra-wm/dispatch-base/src/output_cycle",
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
        "packages/stilra-wm/output/src",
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
        "packages/stilra-wm/render/src",
        "packages/stilra-wm/scanout-model/src",
        "packages/stilra-wm/scene/src",
        "packages/stilra-wm/state/src",
        "packages/stilra-wm/view-model/src",
        "packages/stilra-wm/window/src",
        "packages/stilra-wm/window-ops/src/overview.rs",
        "packages/stilra-wm/commit-apply/src",
        "packages/stilra-wm/testbed/src",
        "packages/stilra-wm/core/api/src",
        "packages/stilra-wm/dispatch-base/src",
        "packages/stilra-wm/main/tests/unit/render",
        "packages/stilra-wm/window-ops/src",
    ],
    replaces: "none (SDR tuning beside an HDR output ran only on the software renderer)",
    ..Meta::DEFAULT
};

/// Each output; WM-1 (HDR) is left of WM-2 (SDR).
const SIZE: (i32, i32) = (320, 240);
const BACKGROUND: [u8; 3] = [46, 46, 46];
const WINDOW: [u8; 3] = [200, 40, 90];
const TUNING: &str = " brightness = 60\n night-temperature = 4200\n sdr-gamut = native\n";
const NATIVE: &str = " sdr-gamut = native\n";
const IDLE: &str = "idle {\n dim = 1s\n lock = off\n screen-off = off\n}\n";
/// Fades (night light) are over once nothing changes for this long.
const QUIET: std::time::Duration = std::time::Duration::from_millis(250);

fn config(output: &str, idle: &str) -> String {
    let [r, g, b] = BACKGROUND;
    let outputs = "output WM-1 {\n hdr = yes\n}\noutput WM-2 {\n hdr = no\n}\n";
    let theme = format!("theme {{\n desktop-background = #{r:02x}{g:02x}{b:02x}\n}}\n");
    let share = "screenshare {\n direct = allow\n}\n";

    hdr::config(None, output, &format!("{outputs}{theme}{share}{idle}"))
}

fn rgb([r, g, b]: [u8; 3]) -> u32 {
    u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
}

/// An SDR code in the ten-bit frame of an SDR output (8-bit scaled, as KMS widens it).
fn widened(color: [u8; 3]) -> [u16; 3] {
    color.map(|c| u16::from(c) * 4 + (u16::from(c) >> 6))
}

/// Sends a capture request to client `app` and waits for capture number `seq`.
fn capture(journey: &mut Journey, app: usize, seq: u32) {
    journey.app(app).send("c");
    let done = format!("captured {seq} ");
    journey.until(&format!("capture {seq}"), |j| {
        j.app(app).log().contains(&done)
    });
}

/// Pixels of `columns` where `shown` and `want` differ by more than `tolerance`.
fn differing(
    (gpu, cpu): (&Codes, &Codes),
    columns: std::ops::Range<usize>,
    tolerance: u16,
) -> Vec<String> {
    let mut off = Vec::new();

    for y in 0..gpu.height {
        for x in columns.clone() {
            let (got, want) = (gpu.at(x, y), cpu.at(x, y));

            if got.iter().zip(want).any(|(g, w)| g.abs_diff(w) > tolerance) {
                off.push(format!("({x}, {y}): {got:?} vs {want:?}"));
            }
        }
    }

    off
}

/// `veil`: the dim stage veils the display (only) before the captures.
fn mixed(output: &str, veil: bool) {
    let options = Options {
        size: SIZE,
        outputs: 2,
        desktop: Desktop::Own(
            "the exact pixel check needs the case's uniform desktop-background colour",
        ),
        ..Options::default()
    };

    stilra_journey::run(&HDR_MIXED_TUNED, options, |journey| {
        journey.fixture_edid(&hdr::edid(&hdr::PRIMARIES));
        let idle = if veil { IDLE } else { "" };
        assert_eq!(
            journey.configure(&config(output, idle)),
            Vec::<String>::new()
        );
        let client = journey.add_client();
        journey.client(client).create_window("left", rgb(WINDOW));
        journey.client(client).create_window("right", rgb(WINDOW));
        journey.until("both windows to map", |j| j.windows().len() == 2);
        journey.until_quiet(QUIET);

        if veil {
            journey.advance(std::time::Duration::from_secs(3));
            journey.until_quiet(std::time::Duration::from_millis(100));
        }

        // Tuned or veiled without a capture: the display the capture must not change.
        let display = journey.codes();
        let out = journey.root().join("capture.raw");
        let path = out.to_str().expect("utf-8").to_owned();
        let app = journey.flow_piped(
            &["screencopy-shm", &path],
            &[("WM_TEST_CAPTURE_OUTPUT", "1")],
        );
        journey.until("the capture to start", |j| {
            j.app(app).log().contains("capture ready")
        });
        journey.frames(2);
        capture(journey, app, 1);
        assert!(
            journey.composed_on_gpu(),
            "the mixed frame (tuned or veiled) was composed by the CPU path, not Vulkan"
        );
        let shown = journey.codes();
        let captured = std::fs::read(&out).expect("read the capture");

        let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
        assert_eq!((shown.width, shown.height), (2 * w, h));
        let off = differing((&shown, &display), 0..w, u16::from(hdr::TOLERANCE));
        assert!(
            off.is_empty(),
            "HDR output changed under the capture: {} pixels, first {:?}",
            off.len(),
            &off[..off.len().min(6)]
        );
        let off = differing((&shown, &display), w..2 * w, 0);
        assert!(
            off.is_empty(),
            "SDR output changed under the capture: {} pixels, first {:?}",
            off.len(),
            &off[..off.len().min(6)]
        );
        assert_ne!(
            shown.at(w + 8, h - 8),
            widened(BACKGROUND),
            "the SDR output is tuned or veiled"
        );

        assert_eq!(captured.len(), w * h * 3, "capture size");

        // Both windows tile on WM-1: the SDR output's untuned scene is the background.
        for name in ["left", "right"] {
            let rect = journey.window(name).rect.expect("laid out");
            assert!(rect[0] + rect[2] <= w as i32, "{name} is on WM-1: {rect:?}");
        }

        let off = captured
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|p| **p != BACKGROUND)
            .count();
        assert_eq!(off, 0, "the capture of the SDR output is tuned or veiled");
    });
}

#[test]
fn hdr_mixed_tuned() {
    mixed(TUNING, false);
}

/// Darkness of the settled dim veil (`wm_session::idle::veil` `DIM_ALPHA`).
const DIM_ALPHA: u32 = 160;

/// A ten-bit SDR code (widened from eight bits) under the veil, as SDR mode shades it.
fn shaded(code: [u16; 3]) -> [u16; 3] {
    widened(code.map(|c| (((u32::from(c) >> 2) * (255 - DIM_ALPHA) + 127) / 255) as u8))
}

/// Tuned SDR beside HDR, veiled, while a frame capture runs. Values come from the
/// documented behaviour: the capture is the untuned scene, the display is the tuned
/// scene under the veil, the same as without the capture.
#[test]
fn hdr_mixed_tuned_veil() {
    let options = Options {
        size: SIZE,
        outputs: 2,
        desktop: Desktop::Own(
            "the exact pixel check needs the case's uniform desktop-background colour",
        ),
        ..Options::default()
    };

    stilra_journey::run(&HDR_MIXED_TUNED, options, |journey| {
        journey.fixture_edid(&hdr::edid(&hdr::PRIMARIES));
        let errors = journey.configure(&config(TUNING, IDLE));
        assert_eq!(errors, Vec::<String>::new());
        let client = journey.add_client();
        journey.client(client).create_window("left", rgb(WINDOW));
        journey.client(client).create_window("right", rgb(WINDOW));
        journey.until("both windows to map", |j| j.windows().len() == 2);
        journey.until_quiet(QUIET);
        let tuned = journey.codes();

        journey.advance(std::time::Duration::from_secs(3));
        journey.until_quiet(std::time::Duration::from_millis(100));
        // Tuned and veiled without a capture: the display the capture must not change.
        let display = journey.codes();
        let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
        let corner = [(8, h - 8), (w + 8, h - 8)];

        for (x, y) in corner {
            let (before, after) = (tuned.at(x, y), display.at(x, y));
            assert!(
                after.iter().zip(before).all(|(a, b)| *a < b),
                "({x}, {y}) is not veiled: {after:?} after {before:?}"
            );
        }

        let off: Vec<_> = (0..h)
            .flat_map(|y| (w..2 * w).map(move |x| (x, y)))
            .filter(|&(x, y)| display.at(x, y) != shaded(tuned.at(x, y)))
            .collect();
        assert!(
            off.is_empty(),
            "SDR output: veil not over the tuned codes at {:?}",
            &off[..off.len().min(6)]
        );

        let out = journey.root().join("capture.raw");
        let path = out.to_str().expect("utf-8").to_owned();
        let app = journey.flow_piped(
            &["screencopy-shm", &path],
            &[("WM_TEST_CAPTURE_OUTPUT", "1")],
        );
        journey.until("the capture to start", |j| {
            j.app(app).log().contains("capture ready")
        });
        journey.frames(2);
        capture(journey, app, 1);
        assert!(
            journey.composed_on_gpu(),
            "the tuned, veiled, captured mixed frame was composed by the CPU path, not Vulkan"
        );
        let shown = journey.codes();
        let captured = std::fs::read(&out).expect("read the capture");

        let off = differing((&shown, &display), 0..w, u16::from(hdr::TOLERANCE));
        assert!(
            off.is_empty(),
            "HDR output changed under the capture: {:?}",
            &off[..off.len().min(6)]
        );
        let off = differing((&shown, &display), w..2 * w, 0);
        assert!(
            off.is_empty(),
            "SDR output changed under the capture: {:?}",
            &off[..off.len().min(6)]
        );

        assert_eq!(captured.len(), w * h * 3, "capture size");

        // Both windows tile on WM-1: the SDR output's untuned scene is the background.
        for name in ["left", "right"] {
            let rect = journey.window(name).rect.expect("laid out");
            assert!(rect[0] + rect[2] <= w as i32, "{name} is on WM-1: {rect:?}");
        }

        let off = captured
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|p| **p != BACKGROUND)
            .count();
        assert_eq!(
            off, 0,
            "captured pixels tuned or veiled (want the background)"
        );
    });
}

#[test]
fn hdr_mixed_veil() {
    mixed(NATIVE, true);
}

stilra_journey::catalog!(HDR_MIXED_TUNED);
