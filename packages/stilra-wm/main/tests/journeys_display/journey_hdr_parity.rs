//! HDR output versus SDR mode: untagged windows take gamma 2.2, sRGB-tagged ones the
//! piecewise sRGB decode into native PQ codes, and brightness plus night light (native
//! gamut, then an ICC profile) dim and warm SDR content in HDR mode as in SDR mode.

use std::time::Duration;
use stilra_journey::{Control, Journey, Meta, Options, hdr};

const HDR_PARITY: Meta = Meta {
    name: "hdr_parity",
    risk: "an sRGB-tagged window converts differently from an untagged one on an HDR output, \
           or brightness, night light or an ICC profile change SDR content differently in \
           HDR mode than in SDR mode",
    doc: "docs/usage/display.md#color-management",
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
    replaces: "python journey hdr_parity.py tagged and tuning (case hdr-parity), Vulkan; the \
               desktop background stands in for the solid wallpaper client",
    ..Meta::DEFAULT
};

const SWATCH: [u8; 3] = [200, 40, 90];
const GRAYS: [u8; 3] = [46, 128, 220];
const TUNING: &str = " brightness = 60\n night-temperature = 4200\n";
/// A tuned HDR code decoded by the gray transfer may differ by this many 8-bit steps
/// from the SDR-mode code (hdr_parity.py `near(.., 3)`): the HDR path applies
/// brightness and night light in light, SDR mode to gamma-encoded codes.
const TUNED: u8 = 3;
/// Fades (night light, crossfades) are over once nothing changes for this long.
const QUIET: Duration = Duration::from_millis(250);

fn background([r, g, b]: [u8; 3]) -> String {
    format!("theme {{\n desktop-background = #{r:02x}{g:02x}{b:02x}\n}}\n")
}

/// The SDR code a PQ code stands for when SDR white is [`hdr::WHITE`] (gray decode).
fn scaled(code: u16) -> u8 {
    (255.0 * (hdr::pq_nits(code) / hdr::WHITE).powf(1.0 / 2.2)).round() as u8
}

/// `native`: night light tints the gray, so undo the panel-to-BT.2020 matrix of the
/// native gamut (SDR mode shows its codes on the panel primaries), as hdr_parity.py.
fn tuning(journey: &mut Journey, output: &str, label: &str, native: bool) {
    let decoder = hdr::Decoder::new(true);
    let decode = |codes: [u16; 3]| {
        if native {
            decoder.decode(codes)
        } else {
            codes.map(scaled)
        }
    };

    for gray in GRAYS {
        let color = [gray; 3];
        let mut shown = Vec::new();

        for mode in ["no", "yes"] {
            let text = hdr::config(Some(mode), output, &background(color));
            assert_eq!(journey.configure(&text), Vec::<String>::new(), "{label}");
            journey.until_quiet(QUIET);
            shown.push(if journey.signals_hdr() {
                decode(journey.codes().at(120, 120))
            } else {
                journey.frame().rgb(120, 120)
            });
        }

        let [sdr, hdr] = shown[..] else {
            unreachable!()
        };

        assert!(
            sdr != color,
            "{label} {color:?}: brightness/night left SDR unchanged"
        );
        let off = stilra_journey::frame::distance(sdr, hdr);
        assert!(
            off <= TUNED,
            "{label} {color:?}: HDR decodes to {hdr:?}, SDR shows {sdr:?}"
        );
    }
}

/// A matrix display profile with Display P3 colorants (D50) and the default 2.2 response.
fn icc_profile() -> Vec<u8> {
    let fixed = |values: &[f64]| -> Vec<u8> {
        let words = values
            .iter()
            .map(|v| ((v * 65536.0).round() as i32).to_be_bytes());
        words.flatten().collect()
    };

    let colorants = [
        [0.5151, 0.2412, -0.0011],
        [0.2920, 0.6922, 0.0419],
        [0.1571, 0.0666, 0.7841],
    ];
    let mut header = vec![0u8; 128];
    header[8..12].copy_from_slice(&[2, 0x40, 0, 0]);
    header[12..24].copy_from_slice(b"mntrRGB XYZ ");
    header[36..40].copy_from_slice(b"acsp");
    header[68..80].copy_from_slice(&fixed(&[0.9642, 1.0, 0.8249]));
    let mut table = 3u32.to_be_bytes().to_vec();
    let mut data = Vec::new();

    for (tag, xyz) in [b"rXYZ", b"gXYZ", b"bXYZ"].into_iter().zip(colorants) {
        table.extend_from_slice(tag);
        table.extend_from_slice(&(128 + 40 + data.len() as u32).to_be_bytes());
        table.extend_from_slice(&20u32.to_be_bytes());
        data.extend_from_slice(b"XYZ \0\0\0\0");
        data.extend(fixed(&xyz));
    }

    let mut profile = [header, table, data].concat();
    let length = (profile.len() as u32).to_be_bytes();
    profile[0..4].copy_from_slice(&length);

    profile
}

fn tagged(journey: &mut Journey) {
    let text = hdr::config(Some("yes"), " sdr-gamut = native\n", "");
    journey.configure(&text);
    let channels = SWATCH.map(|c| c.to_string());
    let args = |kind: &'static str| {
        [
            kind,
            channels[0].as_str(),
            channels[1].as_str(),
            channels[2].as_str(),
        ]
    };

    journey.flow(&args("color-swatch-none"));
    journey.until("the untagged swatch to map", |j| j.windows().len() == 1);
    let untagged_id = journey.windows()[0].id;
    journey.flow(&args("color-swatch-srgb"));
    journey.until("the tagged swatch to map", |j| j.windows().len() == 2);
    journey.until_quiet(QUIET);
    let codes = journey.codes();
    let mut windows = journey.windows();
    windows.sort_by_key(|window| window.id != untagged_id);
    let found: Vec<[u16; 3]> = windows
        .iter()
        .map(|window| {
            let [x, y, ..] = window.content.expect("laid out");
            codes.at(x as usize + 40, y as usize + 40)
        })
        .collect();
    let tolerance = u16::from(hdr::TOLERANCE);
    let near = |got: [u16; 3], want: [u16; 3]| {
        got.iter()
            .zip(want)
            .all(|(g, w)| g.abs_diff(w) <= tolerance)
    };

    let untagged = hdr::encode(SWATCH, true, hdr::WHITE);
    let piecewise = hdr::encode_light(SWATCH.map(srgb_light), true, hdr::WHITE);

    assert!(
        near(found[0], untagged),
        "untagged swatch {:?}, gamma 2.2 codes {untagged:?}",
        found[0]
    );
    // FINDING (lead): hdr_parity.py asserts tagged == untagged, but the product decodes
    // the sRGB transfer piecewise, 7 green codes apart; the Python leg reads a stale frame.
    assert!(
        near(found[1], piecewise),
        "sRGB-tagged swatch {:?}, piecewise sRGB codes {piecewise:?}",
        found[1]
    );
}

/// The piecewise sRGB decode (IEC 61966-2-1) of an 8-bit code.
fn srgb_light(code: u8) -> f64 {
    let v = f64::from(code) / 255.0;

    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

#[test]
fn hdr_parity() {
    stilra_journey::run(&HDR_PARITY, Options::default(), |journey| {
        journey.fixture_edid(&hdr::edid(&hdr::PRIMARIES));
        tuning(
            journey,
            &format!("{TUNING} sdr-gamut = native\n"),
            "native gamut",
            true,
        );
        let profile = journey.home().join("panel.icc");
        std::fs::write(&profile, icc_profile()).expect("write the profile");
        tuning(
            journey,
            &format!("{TUNING} icc = {}\n", profile.display()),
            "icc profile",
            false,
        );
        tagged(journey);
    });
}

stilra_journey::catalog!(HDR_PARITY);
