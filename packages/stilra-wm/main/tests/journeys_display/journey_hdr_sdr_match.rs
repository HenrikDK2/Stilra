//! SDR content on an HDR output reproduces the panel's SDR mode: a gray ramp and the
//! primaries reach the frame as the PQ codes of `sdr-gamut = native|srgb` at the EDID
//! white, and the HDR report the bundles carry names every diagnostics field.

use std::fmt::Write as _;

use stilra_journey::{Control, Desktop, Journey, Meta, Options, hdr};

const HDR_SDR_MATCH: Meta = Meta {
    name: "hdr_sdr_match",
    risk: "SDR content on an HDR output gets the wrong PQ codes (wrong SDR white, transfer, \
           or gamut matrix for `sdr-gamut = native|srgb`), or the HDR report drops or \
           misstates an EDID, white, gamut or decision field",
    doc: "docs/usage/display.md#color-management",
    paths: &[
        "packages/stilra-wm/main/src/render",
        "packages/stilra-wm/kms/api/src/report.rs",
        "libs/platform/display",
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
        "packages/stilra-wm/main/tests/unit/render",
        "packages/stilra-wm/window-ops/src",
    ],
    replaces: "python journey hdr_sdr_match.py and hdr_report.py check (case hdr-sdr-match); \
               the desktop background stands in for the solid wallpaper client; the bundle \
               and crash zips (Python bundler, crash script) are tier 2",
    ..Meta::DEFAULT
};

/// 0, .05, .18, .5 and 1 of full scale, then the primaries.
const COLORS: [[u8; 3]; 8] = [
    [0, 0, 0],
    [13, 13, 13],
    [46, 46, 46],
    [128, 128, 128],
    [255, 255, 255],
    [255, 0, 0],
    [0, 255, 0],
    [0, 0, 255],
];

fn background(color: [u8; 3]) -> String {
    let [r, g, b] = color;
    format!("theme {{\n desktop-background = #{r:02x}{g:02x}{b:02x}\n}}\n")
}

fn ramp(journey: &mut Journey, native: bool) {
    let gamut = if native { "native" } else { "srgb" };

    for color in COLORS {
        let output = format!(" sdr-gamut = {gamut}\n");
        let text = hdr::config(Some("yes"), &output, &background(color));
        assert_eq!(journey.configure(&text), Vec::<String>::new());
        let want = hdr::encode(color, native, hdr::WHITE);
        let mut last = [0; 3];
        journey.until_codes(&format!("{gamut} {color:?} as {want:?}"), |codes| {
            let (w, h) = (codes.width, codes.height);
            let spots = [(120, 120), (w - 30, 30), (w - 30, h - 30)];
            last = codes.at(120, 120);
            spots.iter().all(|&(x, y)| {
                let got = codes.at(x, y);
                got.iter()
                    .zip(want)
                    .all(|(g, w)| g.abs_diff(w) <= u16::from(hdr::TOLERANCE))
            })
        });
        assert!(last != [0; 3] || color == [0; 3], "{color:?} shows black");
    }

    let status = journey.hdr_status();
    assert!(status.contains(&format!("gamut={gamut}")), "{status}");
    assert!(status.contains("white=400 nits (source edid)"), "{status}");
}

fn field<'a>(text: &'a str, name: &str) -> &'a str {
    text.lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix(": "))
        .unwrap_or_else(|| panic!("{name} missing from report:\n{text}"))
}

fn xy([x, y]: [f64; 2]) -> String {
    let q = |v: f64| (v * 1024.0).round() / 1024.0;
    format!("({:.4},{:.4})", q(x), q(y))
}

fn report(journey: &mut Journey) {
    journey.configure(&hdr::config(Some("yes"), "", ""));
    let text = journey.ctl("report").expect("report");
    let raw = hdr::edid(&hdr::PRIMARIES);
    let [r, g, b, w] = hdr::PRIMARIES.map(xy);
    let exact = [
        ("pnp-id", "STL".to_owned()),
        ("serial", "0".to_owned()),
        ("name", "-".to_owned()),
        ("edid-source", "fixture.edid".to_owned()),
        ("edid-bytes", raw.len().to_string()),
        (
            "edid-hex",
            raw.iter().fold(String::new(), |mut hex, byte| {
                let _ = write!(hex, "{byte:02x}");
                hex
            }),
        ),
        ("hdr-block-raw", "060501616000".to_owned()),
        ("eotf-bits", "0x05".to_owned()),
        ("colorimetry-bits", "none".to_owned()),
        ("displayid-luminance", "none".to_owned()),
        ("edid-primaries", format!("R{r} G{g} B{b} W{w}")),
        ("gamut-validation", "ok".to_owned()),
        ("framebuffer-format", "-".to_owned()),
        ("white", "400 nits (source edid)".to_owned()),
        ("gamut", "native".to_owned()),
        ("metadata-mode", "Average".to_owned()),
        ("decision", "HDR".to_owned()),
        ("fallback-reason", "-".to_owned()),
    ];

    for (name, want) in exact {
        assert_eq!(field(&text, name), want, "report field {name}");
    }

    for (name, start) in [
        ("product-code", "0x0000"),
        ("max-luminance-raw", "97 "),
        ("frame-average-raw", "96 (400."),
        ("min-luminance-raw", "0 "),
        ("infoframe-bytes", "none"),
    ] {
        assert!(field(&text, name).starts_with(start), "report field {name}");
    }

    assert!(text.contains("kms: none"), "{text}");
}

#[test]
fn hdr_sdr_match() {
    stilra_journey::run(
        &HDR_SDR_MATCH,
        Options {
            desktop: Desktop::Own(
                "the exact pixel check needs the case's uniform desktop-background colour",
            ),
            ..Options::default()
        },
        |journey| {
            journey.fixture_edid(&hdr::edid(&hdr::PRIMARIES));
            ramp(journey, true);
            ramp(journey, false);
            let red = [255, 0, 0];
            assert_ne!(
                hdr::encode(red, true, 400.0),
                hdr::encode(red, false, 400.0)
            );
            assert!(
                journey.windows().is_empty(),
                "the background is all the frame shows"
            );
            report(journey);
        },
    );
}

stilra_journey::catalog!(HDR_SDR_MATCH);
