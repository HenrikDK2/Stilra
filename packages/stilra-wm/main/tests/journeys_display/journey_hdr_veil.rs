//! A frame capture while the dim veil shows, on one output in HDR mode, SDR mode
//! and SDR mode with brightness and night light:
//! Vulkan composes every frame, the veil darkens the display only (the captured
//! buffer is unveiled) and the captured buffer holds the window's own codes.

use std::time::Duration;
use stilra_journey::{Control, Desktop, Journey, Meta, Options, hdr};

const HDR_VEIL: Meta = Meta {
    name: "hdr_veil",
    risk: "a frame capture while the dim veil shows leaks the veil into the captured \
           buffer or leaves it off the display",
    doc: "docs/usage/display.md#hdr",
    paths: &[
        "packages/stilra-wm/main/src/render",
        "packages/stilra-wm/main/src/session/idle",
        "packages/stilra-wm/idle/src",
        "packages/stilra-wm/session/src/idle",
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
        "packages/stilra-wm/ops-base/src",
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
        "packages/stilra-wm/main/tests/unit/render",
        "packages/stilra-wm/main/tests/unit/session/idle",
        "packages/stilra-wm/window-ops/src",
    ],
    replaces: "the removed journey suite.py SOFTWARE_CASES capture-veil (a capture under the \
               veil ran only on the software renderer)",
    ..Meta::DEFAULT
};

const SIZE: (i32, i32) = (480, 320);
const BACKGROUND: [u8; 3] = [46, 46, 46];
const WINDOW: [u8; 3] = [200, 40, 90];
const NATIVE: &str = " sdr-gamut = native\n";
/// SDR tuning: the veil darkens the tuned display, captures stay untuned.
const TUNED: &str = " sdr-gamut = native\n brightness = 60\n night-temperature = 4200\n";

fn config(hdr_mode: &str, output: &str) -> String {
    let [r, g, b] = BACKGROUND;
    let theme = format!("theme {{\n desktop-background = #{r:02x}{g:02x}{b:02x}\n}}\n");
    let share = "screenshare {\n direct = allow\n}\n";
    let idle = "idle {\n dim = 1s\n lock = off\n screen-off = off\n}\n";

    hdr::config(Some(hdr_mode), output, &format!("{theme}{share}{idle}"))
}

fn rgb([r, g, b]: [u8; 3]) -> u32 {
    u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
}

/// Sends `command` to capture client `app` and waits for capture number `seq`.
fn capture(journey: &mut Journey, app: usize, seq: u32) {
    journey.app(app).send("c");
    let done = format!("captured {seq} ");
    journey.until(&format!("capture {seq}"), |j| {
        j.app(app).log().contains(&done)
    });
}

fn veiled(hdr_mode: &str, output: &str, args: &[&str]) {
    let options = Options {
        size: SIZE,
        desktop: Desktop::Own(
            "the exact pixel check needs the case's uniform desktop-background colour",
        ),
        ..Options::default()
    };

    stilra_journey::run(&HDR_VEIL, options, |journey| {
        journey.fixture_edid(&hdr::edid(&hdr::PRIMARIES));
        assert_eq!(
            journey.configure(&config(hdr_mode, output)),
            Vec::<String>::new()
        );
        journey.set_frames_cursor(true);
        let client = journey.add_client();
        journey.client(client).create_window("window", rgb(WINDOW));
        journey.until("the window to map", |j| j.windows().len() == 1);

        let out = journey.root().join("capture.raw");
        let mut command = args.to_vec();
        let path = out.to_str().expect("utf-8").to_owned();
        command.push(&path);
        let app = journey.flow_piped(&command, &[("WM_TEST_CAPTURE_OUTPUT", "0")]);
        journey.until("the capture to start", |j| {
            j.app(app).log().contains("capture ready")
        });
        capture(journey, app, 1);
        let clear = journey.codes();

        // The dim stage veils the screen a second after the last input.
        journey.advance(Duration::from_secs(3));
        journey.until_quiet(Duration::from_millis(100));

        capture(journey, app, 2);
        assert!(
            journey.composed_on_gpu(),
            "the frame under a capture and the veil was composed by the CPU path, not Vulkan"
        );
        let shown = journey.codes();
        let captured = std::fs::read(&out).expect("read the capture");

        let window = journey.window("window").rect.expect("laid out");
        let at = (
            (window[0] + window[2] / 2) as usize,
            (window[1] + window[3] / 2) as usize,
        );

        if hdr_mode == "yes" {
            let words = |bytes: &[u8]| -> Vec<u16> {
                let pairs = bytes.as_chunks::<2>().0.iter();
                pairs.map(|pair| u16::from_le_bytes(*pair)).collect()
            };

            let captured = words(&captured);
            // Unveiled: the window at its own PQ code.
            let index = (at.1 * SIZE.0 as usize + at.0) * 3;
            let want = hdr::encode(WINDOW, true, hdr::WHITE);
            let got = &captured[index..index + 3];
            let near = got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 1);
            assert!(
                near,
                "the capture shows the unveiled window {want:?}, got {got:?}"
            );
        } else {
            let index = (at.1 * SIZE.0 as usize + at.0) * 3;
            assert_eq!(
                captured[index..index + 3],
                WINDOW,
                "the capture shows the unveiled window"
            );
        }

        // The display is veiled: the window is darker than before the veil.
        let (before, after) = (clear.at(at.0, at.1), shown.at(at.0, at.1));
        assert!(
            after.iter().zip(before).all(|(a, b)| *a < b),
            "the veil darkens the shown window: {after:?} vs {before:?}"
        );
    });
}

#[test]
fn hdr_veil_capture() {
    veiled("yes", NATIVE, &["screencopy-hdr"]);
}

#[test]
fn sdr_veil_capture() {
    veiled("no", NATIVE, &["screencopy-shm"]);
}

#[test]
fn tuned_veil_capture() {
    veiled("no", TUNED, &["screencopy-shm"]);
}

stilra_journey::catalog!(HDR_VEIL);
