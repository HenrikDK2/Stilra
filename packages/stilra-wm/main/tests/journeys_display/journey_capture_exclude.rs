//! A frame capture with screenshare exclusions, on one output in HDR and in SDR
//! mode: Vulkan composes every frame, the excluded window shows on the display
//! but the capture shows what lies under it (the desktop background).

use stilra_journey::{Control, Desktop, Journey, Meta, Options, hdr};

const CAPTURE_EXCLUDE: Meta = Meta {
    name: "capture_exclude",
    risk: "a frame capture that hides excluded content leaks the excluded window into \
           the captured buffer, or restores the wrong pixels under it",
    doc: "docs/usage/capture.md#capture-settings",
    paths: &[
        "packages/stilra-wm/main/src/render",
        "packages/stilra-wm/main/src/capture",
        "packages/stilra-wm/capture/src",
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
        "packages/stilra-wm/view-model/src",
        "packages/stilra-wm/window/src",
        "packages/stilra-wm/window-ops/src/overview.rs",
        "packages/stilra-wm/commit-apply/src",
        "packages/stilra-wm/testbed/src",
        "packages/stilra-wm/core/api/src",
        "packages/stilra-wm/main/tests/unit/capture",
        "packages/stilra-wm/main/tests/unit/render",
        "packages/stilra-wm/window-ops/src",
    ],
    replaces: "none (exclusions under a frame capture ran only on the software renderer)",
    ..Meta::DEFAULT
};

const SIZE: (i32, i32) = (480, 320);
const BACKGROUND: [u8; 3] = [46, 46, 46];
const SHOWN: [u8; 3] = [200, 40, 90];
const SECRET: [u8; 3] = [30, 160, 220];

fn config(hdr_mode: &str) -> String {
    let [r, g, b] = BACKGROUND;
    let theme = format!("theme {{\n desktop-background = #{r:02x}{g:02x}{b:02x}\n}}\n");
    let share = "screenshare {\n direct = allow\n exclude {\n  app-id = \"secret\"\n }\n}\n";

    hdr::config(
        Some(hdr_mode),
        " sdr-gamut = native\n",
        &format!("{theme}{share}"),
    )
}

fn rgb([r, g, b]: [u8; 3]) -> u32 {
    u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
}

/// Sends a capture request to client `app` and waits for capture number `seq`.
fn capture(journey: &mut Journey, app: usize, seq: u32) {
    journey.app(app).send("c");
    let done = format!("captured {seq} ");
    journey.until(&format!("capture {seq}"), |j| {
        j.app(app).log().contains(&done)
    });
}

fn excluded(hdr_mode: &str) {
    let options = Options {
        size: SIZE,
        desktop: Desktop::Own(
            "the exact pixel check needs the case's uniform desktop-background colour",
        ),
        ..Options::default()
    };

    stilra_journey::run(&CAPTURE_EXCLUDE, options, |journey| {
        journey.fixture_edid(&hdr::edid(&hdr::PRIMARIES));
        assert_eq!(journey.configure(&config(hdr_mode)), Vec::<String>::new());
        let client = journey.add_client();
        journey.client(client).create_window("shown", rgb(SHOWN));
        journey.client(client).create_window("secret", rgb(SECRET));
        journey.until("both windows to map", |j| j.windows().len() == 2);

        let out = journey.root().join("capture.raw");
        let path = out.to_str().expect("utf-8").to_owned();
        let app = journey.flow_piped(
            &["screencopy-shm", &path],
            &[("WM_TEST_CAPTURE_OUTPUT", "0")],
        );
        journey.until("the capture to start", |j| {
            j.app(app).log().contains("capture ready")
        });
        journey.frames(2);
        capture(journey, app, 1);
        assert!(
            journey.composed_on_gpu(),
            "the frame under a capture with exclusions was composed by the CPU path, not Vulkan"
        );
        let shown = journey.codes();
        let captured = std::fs::read(&out).expect("read the capture");
        assert_eq!(
            captured.len(),
            (SIZE.0 * SIZE.1 * 3) as usize,
            "capture size"
        );

        let center = |name: &str| {
            let rect = journey.window(name).rect.expect("laid out");
            (
                (rect[0] + rect[2] / 2) as usize,
                (rect[1] + rect[3] / 2) as usize,
            )
        };

        let pixel = |(x, y): (usize, usize)| {
            let index = (y * SIZE.0 as usize + x) * 3;
            [captured[index], captured[index + 1], captured[index + 2]]
        };

        let (secret, visible) = (center("secret"), center("shown"));
        assert_eq!(pixel(visible), SHOWN, "the capture shows the other window");
        assert_eq!(
            pixel(secret),
            BACKGROUND,
            "the capture shows the background under the excluded window"
        );
        assert_ne!(
            shown.at(secret.0, secret.1),
            shown.at(visible.0, visible.1),
            "the display shows the excluded window"
        );
    });
}

#[test]
fn hdr_capture_exclude() {
    excluded("yes");
}

#[test]
fn sdr_capture_exclude() {
    excluded("no");
}

stilra_journey::catalog!(CAPTURE_EXCLUDE);
