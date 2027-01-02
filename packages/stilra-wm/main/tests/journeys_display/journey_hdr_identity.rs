//! HDR identity: a desktop scene rendered in HDR mode and decoded back (PQ -> nits ->
//! / white -> inverse SDR-to-BT.2020 matrix -> gamma 2.2) equals the same scene in SDR
//! mode pixel for pixel, in both SDR gamuts and the default (native), with and without
//! the dim veil and with the config-error banner; a native gamut the kernel cannot take
//! falls back to sRGB.

use std::time::Duration;
use stilra_journey::{Control, Frame, Journey, Meta, Options, hdr, hdr::Comparison};

const HDR_IDENTITY: Meta = Meta {
    name: "hdr_identity",
    risk: "SDR content looks different in HDR mode: windows (opaque, translucent, tagged, \
           untagged), layers, the dim veil or the config-error banner decode to other SDR \
           codes than SDR mode shows, or an unusable native gamut is used anyway",
    doc: "docs/usage/display.md#color-management",
    paths: &[
        "packages/stilra-wm/main/src/render",
        "packages/stilra-wm/main/src/session/idle",
        "packages/stilra-wm/idle/src",
        "packages/stilra-wm/session/src/idle",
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
    replaces: "python journey hdr_identity.py identity and unusable_native (case hdr-identity) \
               and python journey hdr_banner.py (case hdr-banner); Vulkan only",
    ..Meta::DEFAULT
};

/// Opaque and translucent (premultiplied ARGB) windows, untagged and sRGB-tagged.
const WINDOWS: [&[&str]; 4] = [
    &["color-swatch-none", "200", "40", "90"],
    &["color-swatch-srgb", "30", "140", "210"],
    &["color-swatch-none", "240", "200", "40", "140"],
    &["color-swatch-srgb", "60", "220", "130", "110"],
];
/// A frame unchanged for this long is final (hdr_identity.py waited 1 s of real time).
const QUIET: Duration = Duration::from_millis(250);
const AWAKE: &str = " dim = off\n lock = off\n screen-off = off\n";
const DIMMING: &str = " dim = 1s\n lock = off\n screen-off = off\n";
/// Opaque `banner-background` of the default theme (libs/services/config/src/theme.rs).
const BANNER: [u8; 3] = [0x1E, 0x21, 0x28];

fn text(mode: &str, gamut: &str, idle: &str, broken: bool) -> String {
    let error = if broken {
        "this is not a config line @@@\n"
    } else {
        ""
    };
    let extra = format!("idle {{\n{idle}}}\n{error}");

    // An empty gamut leaves `sdr-gamut` unset: the default, native. The comment keeps
    // the line count, so the banner names the same broken line.
    let output = if gamut.is_empty() {
        " # sdr-gamut unset\n".to_owned()
    } else {
        format!(" sdr-gamut = {gamut}\n")
    };

    hdr::config(Some(mode), &output, &extra)
}

/// Applies `config` (a broken one keeps the running config and shows the banner)
/// and returns once the presented frame is final.
fn settle(journey: &mut Journey, config: &str, broken: bool) {
    let errors = journey.configure(config);
    assert_eq!(errors.is_empty(), !broken, "config errors: {errors:?}");
    journey.until("animations to settle", |j| j.animation().settled);
    journey.until_quiet(QUIET);
}

fn banner_pixels(frame: &Frame) -> usize {
    use stilra_journey::Pixels;
    let top = [0, 0, frame.width as i32, frame.height as i32 / 3];

    frame.count(top, BANNER, 0)
}

/// SDR shot, HDR shots in both gamuts and the default, SDR shot again: the scene must
/// not change.
/// `broken` shows the banner: the HDR config only reaches the compositor before the
/// broken line is appended, so each mode is applied clean first.
fn identity(journey: &mut Journey, idle: &str, broken: bool) -> Vec<(String, Comparison)> {
    let shoot = |journey: &mut Journey, mode: &str, gamut: &str| {
        if broken {
            settle(journey, &text(mode, gamut, idle, false), false);
        }

        settle(journey, &text(mode, gamut, idle, broken), broken);
    };

    shoot(journey, "no", "srgb");
    let sdr = journey.frame();
    let mut results = Vec::new();

    for (native, gamut) in [(true, "native"), (true, ""), (false, "srgb")] {
        shoot(journey, "yes", gamut);
        let codes = journey.codes();
        let label = if gamut.is_empty() { "default" } else { gamut };
        results.push((label.to_owned(), hdr::compare(&codes, &sdr, native)));
    }

    shoot(journey, "no", "srgb");
    let again = journey.frame();
    let moved = stilra_journey::frame::changed(&again, &sdr, 0);
    assert!(
        moved.is_none(),
        "the scene changed between SDR shots: {moved:?}"
    );
    let banner = banner_pixels(&sdr);
    assert_eq!(
        banner > 2000,
        broken,
        "banner pixels {banner} (config broken: {broken})"
    );

    results
}

fn scene(journey: &mut Journey) {
    for args in WINDOWS {
        journey.flow(args);
    }

    journey.flow(&["255"]);
    journey.until("the scene to map", |j| j.windows().len() == WINDOWS.len());
    settle(journey, &text("no", "srgb", AWAKE, false), false);
    let frame = journey.frame();
    let full = [0, 0, frame.width as i32, frame.height as i32];
    let swatch = stilra_journey::Pixels::count(&frame, full, [200, 40, 90], 0);
    assert!(
        swatch >= 320 * 200,
        "opaque swatch missing from the SDR frame: {swatch}"
    );
}

fn unusable_native(journey: &mut Journey) {
    // White inside the D65 tolerance whose panel-to-BT.2020 blue row sums to 1.12.
    let mut skewed = hdr::PRIMARIES;
    skewed[3] = [0.3032, 0.3145];
    journey.fixture_edid(&hdr::edid(&skewed));
    // Input over plain background ends the dim stage.
    journey.pointer_to(1270.0, 790.0);
    settle(journey, &text("yes", "native", AWAKE, false), false);
    // The opaque untagged swatch shows its sRGB-path codes, not the native ones.
    let swatch = [200, 40, 90];
    let want = hdr::encode(swatch, false, hdr::WHITE);
    assert_ne!(want, hdr::encode(swatch, true, hdr::WHITE));
    let codes = journey.codes();
    assert!(
        hdr::find(&codes, want, 1, 8).is_some(),
        "no swatch through the sRGB fallback ({want:?})"
    );
    let status = journey.hdr_status();
    assert!(status.contains("native gamut unusable"), "{status}");
    journey.fixture_edid(&hdr::edid(&hdr::PRIMARIES));
}

#[test]
fn hdr_identity() {
    stilra_journey::run(&HDR_IDENTITY, Options::default(), |journey| {
        journey.fixture_edid(&hdr::edid(&hdr::PRIMARIES));
        scene(journey);
        let mut results = Vec::new();

        for (veil, idle, broken) in [("clear", AWAKE, false), ("banner", AWAKE, true)] {
            for (gamut, result) in identity(journey, idle, broken) {
                results.push((format!("{veil} {gamut}"), result));
            }
        }

        // The dim stage veils the screen one second after the last input; settling
        // waits out its fade.
        settle(journey, &text("no", "srgb", AWAKE, false), false);
        let clear = journey.frame();
        settle(journey, &text("no", "srgb", DIMMING, false), false);
        let veiled = stilra_journey::frame::changed(&journey.frame(), &clear, 8);
        assert_eq!(
            veiled,
            Some([0, 0, 1280, 800]),
            "the dim stage did not veil the screen"
        );

        for (gamut, result) in identity(journey, DIMMING, false) {
            results.push((format!("dim {gamut}"), result));
        }

        let failed: Vec<_> = results
            .iter()
            .filter(|(_, result)| result.largest > hdr::TOLERANCE)
            .collect();
        assert!(
            failed.is_empty(),
            "HDR frame differs from SDR frame: {failed:?}"
        );
        unusable_native(journey);
    });
}

stilra_journey::catalog!(HDR_IDENTITY);
