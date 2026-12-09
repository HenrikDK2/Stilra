//! The InfoFrame and white of a Samsung G9 class EDID (P3-like primaries, 400 nit
//! frame average, peak code 97) as KWin sends them.
use super::*;
use edid_builder::{self as e, Primaries};

const PRIMARIES: Primaries = [
    [0.680, 0.320],
    [0.265, 0.690],
    [0.150, 0.060],
    [0.3127, 0.3290],
];

fn g9() -> Capabilities {
    let blocks = [e::colorimetry(1 << 7), e::hdr(0x05, &[97, 96, 0])].concat();

    stilra_display::parse(&e::edid(PRIMARIES, 3, &[e::cta(&blocks)])).unwrap()
}

fn words(blob: &[u8; 32]) -> Vec<u16> {
    blob[6..30]
        .chunks(2)
        .map(|pair| u16::from_ne_bytes([pair[0], pair[1]]))
        .collect()
}

fn blob_with(overrides: &Overrides, brightness: u8) -> ([u8; 32], u16) {
    let plan = ConnectorPlan::new(
        Request::Auto,
        Some(&mut g9()),
        &props(),
        &FORMATS,
        overrides,
        brightness,
    );
    let hdr = plan.hdr.unwrap();

    (hdr.metadata, hdr.white)
}

#[test]
fn average_carries_edid_primaries_and_the_frame_average_everywhere() {
    let (blob, white) = blob_with(&Overrides::default(), 100);
    let words = words(&blob);

    // EDID chromaticity is 10-bit; the InfoFrame unit is 0.00002.
    let units = |value: f64| ((value * 1024.).round() / 1024. * 50000.).round() as u16;
    let primaries: Vec<u16> = PRIMARIES.iter().flatten().map(|v| units(*v)).collect();

    assert_eq!(words[..8], primaries[..], "EDID primaries and white");
    assert_eq!(
        words[8..],
        [400, 50, 400, 400],
        "mastering max, min, MaxCLL, MaxFALL"
    );
    assert_eq!(white, 400, "white = frame average inside 200-500");

    let (dim, _) = blob_with(&Overrides::default(), 50);
    assert_eq!(dim, blob, "static: brightness does not move the InfoFrame");
}

#[test]
fn content_keeps_bt2020_peak_and_white() {
    let content = Overrides {
        content_light_levels: true,
        ..Overrides::default()
    };

    let (blob, _) = blob_with(&content, 100);
    let words = words(&blob);

    assert_eq!(
        words[..8],
        [35400, 14600, 8500, 39850, 6550, 2300, 15635, 16450]
    );
    assert_eq!(words[8..], [409, 50, 409, 400], "peak code 97 is 409 nits");
}
