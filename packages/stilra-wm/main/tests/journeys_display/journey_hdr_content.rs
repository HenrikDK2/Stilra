//! HDR content path: PQ clients (no mastering metadata) keep their absolute luminance
//! whatever SDR white is, only they exceed SDR white, SDR white above the output peak
//! is the same for tagged and untagged windows, and the preferred
//! image description reports SDR white as reference white, re-sent on change.

use std::time::Duration;
use stilra_journey::{Control, Journey, Meta, Options, hdr, hdr::Codes};

const HDR_CONTENT: Meta = Meta {
    name: "hdr_content",
    risk: "PQ content in HDR mode is rescaled by SDR white or rolled off without metadata, \
           SDR content exceeds SDR white, tagged and untagged SDR white differ above the \
           output peak, or the preferred description's reference white is wrong or not \
           re-sent when white changes",
    doc: "docs/usage/display.md#hdr",
    paths: &[
        "packages/stilra-wm/main/src/render",
        "packages/stilra-wm/surface-proto/src/color_management.rs",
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
    replaces: "python journey hdr_content.py (case hdr-content) and the pq_unstated_peak and \
               white_above_peak steps of python journey hdr_identity.py (case hdr-identity); \
               `color-levels` carries no metadata, so it stands in for `color-patch-direct`",
    ..Meta::DEFAULT
};

/// The bench PQ client's patches: 100 and 1000 nits (`color-levels 520 769`).
const PATCH: [u16; 2] = [520, 769];
/// PQ without metadata at 400 and 1000 nits (hdr_identity.py `pq_unstated_peak`).
const DIRECT: [u16; 2] = [594, 769];
/// Passthrough and SDR white codes: one PQ step for rounding in the light pass.
const RANK: u16 = 1;

fn sees(codes: &Codes, wants: &[u16]) -> bool {
    wants
        .iter()
        .all(|&want| hdr::find(codes, [want; 3], RANK, 4).is_some())
}

fn wait(journey: &mut Journey, wants: &[u16], what: &str) -> Codes {
    journey.until_codes(what, |codes| sees(codes, wants))
}

fn sdr_white(journey: &mut Journey) {
    let white = hdr::pq_code(hdr::WHITE);
    journey.flow(&["color-swatch-none", "255", "255", "255"]);
    let alone = wait(journey, &[white], "the SDR white window");
    let top = hdr::brightest(&alone, 4);
    assert!(
        top <= white + RANK,
        "SDR-only frame exceeds SDR white: {top} > {white}"
    );

    journey.flow(&["color-levels", "520", "769"]);
    wait(
        journey,
        &[white, PATCH[1]],
        "SDR white beside a 1000 nit patch",
    );
    wait(journey, &PATCH, "PQ patches at SDR white 400");

    let dimmer = hdr::config(Some("yes"), " reference-white = 200\n", "");
    journey.configure(&dimmer);
    let dim = hdr::pq_code(200.0);
    let codes = wait(journey, &[dim], "SDR white at 200 nits");
    assert!(sees(&codes, &PATCH), "PQ patches moved with SDR white 200");
}

fn unstated_peak(journey: &mut Journey) {
    journey.configure(&hdr::config(Some("yes"), "", ""));
    journey.flow(&["color-levels", "594", "769"]);
    wait(
        journey,
        &DIRECT,
        "PQ patch without metadata at the default 1000 nit peak",
    );
}

fn white_above_peak(journey: &mut Journey) {
    let tuned = hdr::config(Some("yes"), " reference-white = 600\n peak = 400\n", "");
    journey.configure(&tuned);
    journey.flow(&["color-swatch-srgb", "255", "255", "255"]);
    let white = [hdr::pq_code(600.0); 3];
    let count = |journey: &mut Journey| journey.windows().len();
    journey.until("the tagged white window", |j| count(j) == 4);
    let codes = wait(
        journey,
        &[white[0]],
        "SDR white at 600 nits over a 400 nit peak",
    );

    // Both white windows, untagged and sRGB-tagged, show the 600 nit codes.
    let shown: Vec<[u16; 3]> = journey
        .windows()
        .iter()
        .map(|window| {
            let [x, y, ..] = window.content.expect("laid out");
            codes.at(x as usize + 40, y as usize + 40)
        })
        .collect();
    let whites = shown
        .iter()
        .filter(|at| at.iter().zip(white).all(|(g, w)| g.abs_diff(w) <= RANK))
        .count();
    assert_eq!(
        whites, 2,
        "windows show {shown:?}; both whites want {white:?}"
    );
}

/// `(min, max, ref)` of every `preferred` line the client printed.
fn preferred_lines(journey: &mut Journey, app: usize) -> Vec<[u32; 3]> {
    journey
        .app(app)
        .log()
        .lines()
        .filter_map(|line| line.strip_prefix("preferred "))
        .map(|words| {
            let value = |key: &str| {
                words
                    .split_whitespace()
                    .find_map(|word| word.strip_prefix(key)?.strip_prefix('='))
                    .and_then(|v| v.parse().ok())
                    .unwrap_or_else(|| panic!("no {key} in {words}"))
            };

            [value("min"), value("max"), value("ref")]
        })
        .collect()
}

fn preferred(journey: &mut Journey) {
    journey.configure(&hdr::config(Some("yes"), "", ""));
    let client = journey.flow(&["color-preferred"]);
    journey.until("the preferred description", |j| {
        !preferred_lines(j, client).is_empty()
    });
    let [low, peak, white] = preferred_lines(journey, client)[0];
    assert_eq!(white, hdr::WHITE as u32, "reference white is not SDR white");
    assert!(peak > white && low < white * 10000, "{low} {peak} {white}");

    journey.configure(&hdr::config(Some("yes"), " reference-white = 250\n", ""));
    journey.until("the description re-sent on a white change", |j| {
        preferred_lines(j, client).len() > 1
    });
    let got = *preferred_lines(journey, client).last().expect("a line");
    assert_eq!(got[2], 250, "white change not re-sent: {got:?}");
    assert_eq!(
        [got[0], got[1]],
        [low, peak],
        "panel peak/min changed with white"
    );
}

#[test]
fn hdr_content() {
    stilra_journey::run(&HDR_CONTENT, Options::default(), |journey| {
        journey.fixture_edid(&hdr::edid(&hdr::PRIMARIES));
        journey.configure(&hdr::config(Some("yes"), "", ""));
        journey.advance(Duration::ZERO);
        sdr_white(journey);
        unstated_peak(journey);
        white_above_peak(journey);
        preferred(journey);
    });
}

stilra_journey::catalog!(HDR_CONTENT);
