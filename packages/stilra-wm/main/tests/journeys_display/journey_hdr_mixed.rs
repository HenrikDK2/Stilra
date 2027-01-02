//! One HDR and one SDR output side by side: the HDR output shows SDR content as native
//! gamut PQ codes and the HDR-tagged surface at its own luminance, the SDR output keeps
//! SDR codes, a window spanning both converts per output, and Vulkan composes the frame.

use stilra_journey::{
    BUTTON_LEFT, Control, Desktop, Journey, KEY_LEFTMETA, Meta, Options, hdr, hdr::Codes,
};

const HDR_MIXED: Meta = Meta {
    name: "hdr_mixed",
    risk: "with one HDR and one SDR output the frame is not composed on Vulkan, or an \
           output gets the other's encoding: SDR codes on the HDR output, PQ codes on the \
           SDR output, a spanning window converted once for both, or the HDR-tagged \
           surface losing its luminance",
    doc: "docs/usage/display.md#hdr",
    paths: &[
        "packages/stilra-wm/main/src/render",
        "packages/stilra-wm/main/src/output",
        "packages/stilra-wm/dispatch-base/src/output_cycle",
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
    replaces: "the removed journey suite.py SOFTWARE_CASES hdr-parity (mixed HDR and SDR \
               outputs ran only on the software renderer; no Python case asserted pixels)",
    ..Meta::DEFAULT
};

/// Each output; WM-1 (HDR) is left of WM-2 (SDR).
const SIZE: (i32, i32) = (640, 400);
const BACKGROUND: [u8; 3] = [46, 46, 46];
const TILED: [u8; 3] = [200, 40, 90];
const SPAN: [u8; 3] = [40, 160, 220];
/// The bench PQ client's patches (`color-levels 520 769`): 100 and 1000 nits.
const PATCH: [u16; 2] = [520, 769];
/// Passthrough codes: one PQ step for rounding in the light pass.
const RANK: u16 = 1;

type Probe = (&'static str, (i32, i32), [u16; 3], u16);

fn config() -> String {
    let [r, g, b] = BACKGROUND;
    let outputs = "output WM-1 {\n hdr = yes\n}\noutput WM-2 {\n hdr = no\n}\n";
    let theme = format!("theme {{\n desktop-background = #{r:02x}{g:02x}{b:02x}\n}}\n");

    hdr::config(None, " sdr-gamut = native\n", &format!("{outputs}{theme}"))
}

fn rgb([r, g, b]: [u8; 3]) -> u32 {
    u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
}

/// An SDR code in the ten-bit frame of an SDR output (8-bit scaled, as KMS widens it).
fn widened(color: [u8; 3]) -> [u16; 3] {
    color.map(|c| u16::from(c) * 4 + (u16::from(c) >> 6))
}

fn pq(color: [u8; 3]) -> [u16; 3] {
    hdr::encode(color, true, hdr::WHITE)
}

/// Super+T floats the focused window, Super+drag moves it by `dx` to straddle WM-1/WM-2.
fn float_across(journey: &mut Journey, app_id: &str, dx: i32) {
    journey.key("Super+t");
    journey.until("Super+T to float the window", |j| j.window(app_id).floating);
    let [left, top, width, height] = journey.window(app_id).rect.expect("laid out");
    let (x, y) = (left + width / 2, top + height / 2);
    journey.send_key(KEY_LEFTMETA, true);
    journey.pointer_to(x, y);
    journey.button(BUTTON_LEFT, true);

    // The window stays with the first output while the pointer is on it.
    for step in 1..=8 {
        journey.pointer_to((x + dx * step / 8).min(SIZE.0 - 1), y);
        journey.frames(1);
    }

    journey.button(BUTTON_LEFT, false);
    journey.send_key(KEY_LEFTMETA, false);
    let boundary = SIZE.0;
    journey.until("the window to straddle both outputs", |j| {
        let [x, _, w, _] = j.window(app_id).rect.expect("laid out");
        x + 40 < boundary && x + w - 40 > boundary
    });
}

/// Probes whose pixel is off by more than its tolerance.
fn misses(codes: &Codes, probes: &[Probe]) -> Vec<String> {
    let miss = |&(what, (x, y), want, tolerance): &Probe| {
        let got = codes.at(x as usize, y as usize);
        let off = got.iter().zip(want).any(|(g, w)| g.abs_diff(w) > tolerance);
        off.then(|| format!("{what} at ({x}, {y}): {got:?}, want {want:?}"))
    };

    probes.iter().filter_map(miss).collect()
}

/// Both PQ patches of the HDR-tagged surface pass through on the HDR output.
fn patches(codes: &Codes, boundary: i32) -> bool {
    PATCH.iter().all(|&patch| {
        let found = hdr::find(codes, [patch; 3], RANK, 4);
        found.is_some_and(|(x, _)| x < boundary as usize)
    })
}

#[test]
fn hdr_mixed() {
    let options = Options {
        size: SIZE,
        outputs: 2,
        desktop: Desktop::Own(
            "the exact pixel check needs the case's uniform desktop-background colour",
        ),
        ..Options::default()
    };

    stilra_journey::run(&HDR_MIXED, options, |journey| {
        journey.fixture_edid(&hdr::edid(&hdr::PRIMARIES));
        assert_eq!(journey.configure(&config()), Vec::<String>::new());
        let client = journey.add_client();
        journey.client(client).create_window("span", rgb(SPAN));
        journey.until("the spanning window to map", |j| j.windows().len() == 1);
        float_across(journey, "span", SIZE.0 / 2 + 80);
        journey.client(client).create_window("tiled", rgb(TILED));
        journey.until("the SDR window to map", |j| j.windows().len() == 2);
        journey.flow(&["color-levels", "520", "769"]);
        journey.until("the HDR-tagged surface to map", |j| j.windows().len() == 3);
        journey.until_quiet(std::time::Duration::from_millis(250));

        let windows = journey.windows();
        let content = |app: &str| {
            let found = windows.iter().find(|w| w.app_id.as_deref() == Some(app));
            found.and_then(|w| w.content).expect("laid out")
        };

        let [sx, sy, sw, _] = content("span");
        let [tx, ty, _, th] = content("tiled");
        let (w, h) = SIZE;
        assert!(
            sx < w - 20 && sx + sw > w + 20,
            "span {sx}+{sw} straddles {w}"
        );
        let tolerance = u16::from(hdr::TOLERANCE);
        let probes: [Probe; 7] = [
            ("HDR background", (8, h - 8), pq(BACKGROUND), tolerance),
            ("SDR background", (w + 8, h - 8), widened(BACKGROUND), 1),
            (
                "SDR background, far edge",
                (2 * w - 8, 8),
                widened(BACKGROUND),
                1,
            ),
            (
                "SDR window on HDR",
                (tx + 20, ty + th - 20),
                pq(TILED),
                tolerance,
            ),
            (
                "spanning window, HDR part",
                (w - 20, sy + 20),
                pq(SPAN),
                tolerance,
            ),
            (
                "spanning window, SDR part",
                (w + 20, sy + 20),
                widened(SPAN),
                1,
            ),
            (
                "spanning window, SDR edge",
                (sx + sw - 10, sy + 20),
                widened(SPAN),
                1,
            ),
        ];

        let shown = journey.codes();
        assert_eq!((shown.width, shown.height), (2 * w as usize, h as usize));
        assert!(
            journey.composed_on_gpu(),
            "the mixed HDR/SDR frame was composed by the CPU path, not Vulkan"
        );
        // The frame is quiet, so one read is the settled frame.
        let off = misses(&shown, &probes);
        assert!(off.is_empty(), "mixed frame: {off:?}");
        assert!(
            patches(&shown, w),
            "PQ patches {PATCH:?} not passed through on WM-1"
        );
    });
}

stilra_journey::catalog!(HDR_MIXED);
