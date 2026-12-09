//! Automatic HDR decision on real-world EDID shapes, loaded through the snapshot parser.
use super::*;
use edid_builder::{self as e, DCI_P3, SRGB};

const RGB: u16 = 1 << 7;
const YCC: u16 = 3 << 5;
const PQ_AND_SDR: u8 = 0x05;
const PQ_HLG_SDR: u8 = 0x0d;
const HLG_AND_SDR: u8 = 0x09;
const GOOD_LINK: &str = "max bpc 12 8 6 12\n";
const SNAPSHOT: &str =
    "formats XR24 XR30\nHDR_OUTPUT_METADATA 10 0\nColorspace 11 0 BT2020_RGB 9\n";

struct Outcome {
    plan: ConnectorPlan,
    report: String,
}

/// Runs `edid` and the connector `link` row through snapshot loading, the plan and the report.
fn run(tag: &str, edid: &[u8], link: &str) -> Outcome {
    let dir = std::env::temp_dir().join(format!("wm-monitor-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("edid"), edid).unwrap();
    std::fs::write(dir.join("properties"), format!("{SNAPSHOT}{link}")).unwrap();
    let loaded = snapshot::load(&dir);
    let (mut caps, props, formats) = loaded.unwrap();
    let plan = plan(Request::Auto, Some(&mut caps), &props, &formats);
    let report = snapshot::report_text(&dir, "snapshot", &props, &plan, &Options::default());
    std::fs::remove_dir_all(&dir).unwrap();

    Outcome { plan, report }
}

fn sdr(out: &Outcome, reason: &str) {
    assert!(out.plan.hdr.is_none(), "{}", out.report);
    assert_eq!(
        out.plan.describe(),
        format!("HDR not used (auto): {reason}")
    );

    for line in [
        "decision: SDR".to_owned(),
        format!("fallback-reason: {reason}"),
        "infoframe-bytes: none (no HDR metadata committed)".to_owned(),
        "white: -".to_owned(),
        "gamut: -".to_owned(),
    ] {
        assert!(out.report.contains(&line), "{line}\n{}", out.report);
    }
}

/// The 32-byte infoframe of PQ static metadata type 1, built from the spec layout.
fn infoframe(
    chroma: Option<(e::Primaries, f64)>,
    peak: u16,
    min: u16,
    cll: u16,
    fall: u16,
) -> [u8; 32] {
    let mut blob = [0u8; 32];
    blob[4] = 2;
    let [r, g, b, w] = chroma.map_or(
        [[35400, 14600], [8500, 39850], [6550, 2300], [15635, 16450]],
        |(points, steps)| points.map(|[x, y]| [units(x, steps), units(y, steps)]),
    );
    let words = [
        r[0], r[1], g[0], g[1], b[0], b[1], w[0], w[1], peak, min, cll, fall,
    ];

    for (at, word) in words.iter().enumerate() {
        blob[6 + 2 * at..8 + 2 * at].copy_from_slice(&u16::to_ne_bytes(*word));
    }

    blob
}

struct Expect<'a> {
    /// Mastering maximum, MaxCLL and MaxFALL: the EDID frame average, else the white.
    average: u16,
    /// EDID primaries the InfoFrame carries; `None` is BT.2020.
    /// EDID primaries and the steps per unit of their encoding (10-bit base, 12-bit DisplayID).
    chroma: Option<(e::Primaries, f64)>,
    min: f64,
    white: u16,
    source: &'a str,
    gamut: &'a str,
}

fn hdr(out: &Outcome, want: &Expect) {
    let plan = out.plan.hdr.as_ref().expect(&out.report);
    let expected = infoframe(
        want.chroma,
        want.average,
        (want.min * 10_000.).round() as u16,
        want.average,
        want.average,
    );

    assert_eq!(plan.metadata, expected, "{}", out.report);
    assert_eq!(
        (plan.white, plan.white_source.as_str()),
        (want.white, want.source)
    );
    assert!(out.plan.describe().starts_with("HDR on: format=XR30"));

    for line in [
        "decision: HDR".to_owned(),
        "fallback-reason: -".to_owned(),
        format!("white: {} nits (source {})", want.white, want.source),
        format!("gamut: {}", want.gamut),
        "framebuffer-format: XR30".to_owned(),
        format!("infoframe-bytes: {}", crate::ctl::report::hex(&expected)),
    ] {
        assert!(out.report.contains(&line), "{line}\n{}", out.report);
    }
}

fn tv_blocks(colorimetry: u16, eotfs: u8) -> Vec<u8> {
    [
        e::colorimetry(colorimetry),
        e::hdr(eotfs, &[0x80, 0x40, 0x20]),
    ]
    .concat()
}

#[test]
fn hdmi_tv_with_rgb_colorimetry_gets_hdr_and_the_average_infoframe() {
    // Frame average code 0x40 is 200 nits: the white floor and the whole InfoFrame level.
    let edid = e::edid(SRGB, 2, &[e::cta(&tv_blocks(RGB | YCC, PQ_HLG_SDR))]);
    let peak = e::nits(0x80);
    let want = Expect {
        average: 200,
        chroma: Some((SRGB, 1024.)),
        min: e::min_nits(peak, 0x20),
        white: 200,
        source: "edid",
        gamut: "native",
    };

    hdr(&run("tv", &edid, GOOD_LINK), &want);
}

#[test]
fn hdmi_tv_with_ycbcr_only_colorimetry_stays_sdr_unless_forced() {
    let edid = e::edid(SRGB, 2, &[e::cta(&tv_blocks(YCC, PQ_HLG_SDR))]);
    sdr(
        &run("tv-ycc", &edid, GOOD_LINK),
        "EDID lacks BT2020RGB colorimetry",
    );

    let mut caps = stilra_display::parse(&edid).unwrap();
    let props = {
        let mut p = props();
        p.get_mut(drm::MAX_BPC).unwrap().values = vec![6, 12];
        p
    };

    let forced = plan(Request::On, Some(&mut caps), &props, &FORMATS);
    assert!(forced.hdr.is_some());
    assert_eq!(
        forced.warnings(),
        ["hdr = yes forces PQ: EDID lacks BT2020RGB colorimetry"]
    );
}

#[test]
fn oled_monitor_uses_peak_and_wide_gamut_with_default_black() {
    // Peak code 0x8a is 993 nits, frame average 0x4b is 254 nits; no minimum byte.
    let blocks = [e::colorimetry(RGB), e::hdr(PQ_AND_SDR, &[0x8a, 0x4b, 0])].concat();
    let edid = e::edid(DCI_P3, 3, &[e::cta(&blocks)]);
    let want = Expect {
        average: e::nits(0x4b).round() as u16,
        chroma: Some((DCI_P3, 1024.)),
        min: 0.005,
        white: e::nits(0x4b).round() as u16,
        source: "edid",
        gamut: "native",
    };

    hdr(&run("oled", &edid, GOOD_LINK), &want);
}

#[test]
fn hdr400_lcd_without_luminance_bytes_uses_defaults_not_the_clamp() {
    let blocks = [e::colorimetry(RGB), e::hdr(PQ_AND_SDR, &[])].concat();
    let edid = e::edid(SRGB, 2, &[e::cta(&blocks)]);
    let want = Expect {
        average: 200,
        chroma: Some((SRGB, 1024.)),
        min: 0.005,
        white: 200,
        source: "default",
        gamut: "native",
    };

    hdr(&run("hdr400", &edid, GOOD_LINK), &want);
}

#[test]
fn displayid_only_luminance_feeds_the_infoframe_and_its_primaries_win() {
    // Base primaries are all zero (invalid); DisplayID 2.0 carries the real ones.
    let zero = [[0.; 2]; 4];
    let blocks = [e::colorimetry(RGB), e::hdr(PQ_AND_SDR, &[])].concat();
    let displayid = e::displayid(DCI_P3, 400., 600., 0.05);
    let edid = e::edid(zero, 3, &[e::cta(&blocks), displayid]);
    let want = Expect {
        average: 200,
        chroma: Some((DCI_P3, 4096.)),
        min: 0.05,
        white: 200,
        source: "default",
        gamut: "native",
    };

    hdr(&run("displayid", &edid, GOOD_LINK), &want);
}

#[test]
fn hlg_only_display_stays_sdr() {
    let blocks = [
        e::colorimetry(RGB),
        e::hdr(HLG_AND_SDR, &[0x80, 0x40, 0x20]),
    ]
    .concat();
    let edid = e::edid(SRGB, 2, &[e::cta(&blocks)]);
    sdr(
        &run("hlg", &edid, GOOD_LINK),
        "EDID lacks PQ static metadata type 1",
    );
}

#[test]
fn hdr_block_in_a_broken_extension_is_ignored() {
    let blocks = tv_blocks(RGB, PQ_AND_SDR);

    let mut bad_checksum = e::cta(&blocks);
    bad_checksum[127] ^= 0x55;
    let edid = e::edid(SRGB, 2, &[bad_checksum]);
    sdr(&run("bad-sum", &edid, GOOD_LINK), "no HDR EDID block");

    // The HDR block decodes, then a data block claims more bytes than the block holds.
    let truncated = [blocks.clone(), vec![2 << 5 | 20, 1]].concat();
    let edid = e::edid(SRGB, 2, &[e::cta(&truncated)]);
    sdr(&run("truncated", &edid, GOOD_LINK), "no HDR EDID block");

    // A later healthy extension still supplies HDR.
    let mut bad = e::cta(&blocks);
    bad[127] ^= 0x55;
    let edid = e::edid(SRGB, 2, &[bad, e::cta(&blocks)]);
    assert!(run("second", &edid, GOOD_LINK).plan.hdr.is_some());
}

#[test]
fn primaries_failing_validation_keep_hdr_but_use_srgb() {
    let outside = [[0.75, 0.25], [0.17, 0.80], [0.13, 0.05], [0.3127, 0.3290]];
    let warm = [SRGB[0], SRGB[1], SRGB[2], [0.34, 0.36]];

    for (name, primaries, reason) in [
        ("zero", [[0.; 2]; 4], "chromaticity out of range"),
        ("outside", outside, "primaries outside BT.2020"),
        ("warm", warm, "white far from D65"),
    ] {
        let edid = e::edid(primaries, 2, &[e::cta(&tv_blocks(RGB, PQ_AND_SDR))]);
        let peak = e::nits(0x80);
        let want = Expect {
            average: 200,
            chroma: None,
            min: e::min_nits(peak, 0x20),
            white: 200,
            source: "edid",
            gamut: &format!("srgb ({reason})"),
        };

        let out = run(name, &edid, GOOD_LINK);
        hdr(&out, &want);
        assert!(
            out.report
                .contains(&format!("gamut-validation: rejected ({reason})")),
            "{}",
            out.report
        );
    }
}

#[test]
fn eight_bit_link_stays_sdr() {
    let edid = e::edid(SRGB, 1, &[e::cta(&tv_blocks(RGB, PQ_AND_SDR))]);
    sdr(
        &run("8bpc", &edid, "max bpc 12 8 6 8\n"),
        "max bpc lacks 10 bpc",
    );
}

#[test]
fn hdr_switched_off_in_the_monitor_menu_stays_sdr() {
    // Menu off drops the HDR block, or leaves a block that only lists SDR.
    let no_block = e::edid(SRGB, 2, &[e::cta(&e::colorimetry(RGB))]);
    sdr(&run("menu-gone", &no_block, GOOD_LINK), "no HDR EDID block");

    let sdr_only = [e::colorimetry(RGB), e::hdr(0x01, &[0x80, 0x40, 0x20])].concat();
    let edid = e::edid(SRGB, 2, &[e::cta(&sdr_only)]);
    sdr(
        &run("menu-sdr", &edid, GOOD_LINK),
        "EDID lacks PQ static metadata type 1",
    );
}

#[test]
fn snapshot_accepts_both_max_bpc_spellings_and_blank_lines() {
    let edid = e::edid(SRGB, 2, &[e::cta(&tv_blocks(RGB, PQ_AND_SDR))]);

    for (name, link) in [
        ("kernel", "\nmax bpc 12 8 6 12\n\n"),
        ("legacy", "max_bpc 12 8 6 12\n"),
    ] {
        let out = run(name, &edid, link);
        assert!(out.plan.hdr.is_some(), "{name}\n{}", out.report);
        assert!(out.report.contains("max bpc=8 (id 12)"), "{}", out.report);
    }
}

/// An EDID chromaticity quantized to `steps`, in InfoFrame units of 0.00002.
fn units(value: f64, steps: f64) -> u16 {
    ((value * steps).round() / steps * 50000.).round() as u16
}
