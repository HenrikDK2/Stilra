//! HDR request resolution and automatic enablement from EDID and connector properties.
use super::{
    Options,
    hdr::{ConnectorPlan, Request},
    snapshot,
};

use std::collections::BTreeMap;
use stilra_display::{Capabilities, Overrides};
use stilra_sys::drm::{self, Properties, Property};

const BT2020_RGB: u64 = 9;

mod edid_builder;
mod kwin;
mod monitors;
mod signalling;
mod variants;

/// Colorimetry data block with the BT2020RGB bit (bit 7).
const BT2020_BLOCK: [u8; 4] = [7 << 5 | 3, 0x05, 0x80, 0];

/// EDID 1.4 with one CTA extension; `eotfs` is the HDR static metadata EOTF byte.
/// The panel reports BT2020RGB.
fn edid(eotfs: Option<u8>) -> Vec<u8> {
    let hdr = eotfs.map(|eotfs| vec![7 << 5 | 6, 0x06, eotfs, 0x01, 0x60, 0x50, 0x20]);

    cta_edid(&[BT2020_BLOCK.to_vec(), hdr.unwrap_or_default()].concat())
}

/// EDID 1.4 with one CTA extension holding the data blocks `blocks`.
fn cta_edid(blocks: &[u8]) -> Vec<u8> {
    let mut base = vec![0u8; 128];
    base[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
    base[8..10].copy_from_slice(&[0x04, 0x21]);
    base[18] = 1;
    base[19] = 4;
    base[126] = 1;
    let mut cta = vec![0x02, 3, 0, 0];
    cta.extend(blocks);
    cta[2] = cta.len() as u8;
    cta.resize(128, 0);

    for block in [&mut base, &mut cta] {
        let sum = block[..127].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        block[127] = 0u8.wrapping_sub(sum);
    }

    base.extend(cta);

    base
}

fn caps(eotfs: Option<u8>) -> Capabilities {
    stilra_display::parse(&edid(eotfs)).unwrap()
}

fn prop(id: u32, value: u64, values: &[u64], enums: &[(u64, &str)]) -> Property {
    Property {
        id,
        value,
        flags: 0,
        values: values.to_vec(),
        enums: enums.iter().map(|(v, n)| (*v, (*n).into())).collect(),
    }
}

fn props() -> Properties {
    BTreeMap::from([
        (drm::HDR_OUTPUT_METADATA.into(), prop(10, 0, &[], &[])),
        (
            drm::COLORSPACE.into(),
            prop(11, 0, &[], &[(0, "Default"), (BT2020_RGB, "BT2020_RGB")]),
        ),
        (drm::MAX_BPC.into(), prop(12, 8, &[6, 12], &[])),
    ])
}

const FORMATS: [u32; 2] = [u32::from_le_bytes(*b"XR24"), drm::XR30];

fn plan(
    request: Request,
    caps: Option<&mut Capabilities>,
    props: &Properties,
    formats: &[u32],
) -> ConnectorPlan {
    ConnectorPlan::new(request, caps, props, formats, &Overrides::default(), 100)
}

fn reason(
    request: Request,
    caps: Option<&mut Capabilities>,
    props: &Properties,
    formats: &[u32],
) -> String {
    let plan = plan(request, caps, props, formats);
    assert!(plan.hdr.is_none());

    plan.describe()
}

#[test]
fn request_precedence_is_output_then_flag_then_auto() {
    let mut named = wm_core::config::NamedOutput::new("DP-1");
    let mut opts = Options::default();
    assert_eq!(opts.hdr_request("DP-1"), Request::Auto);

    opts.hdr_flag = Some(true);
    assert_eq!(opts.hdr_request("DP-1"), Request::On);
    opts.hdr_flag = Some(false);
    assert_eq!(opts.hdr_request("DP-1"), Request::Off);

    named.hdr = Some(wm_core::config::HdrMode::On);
    opts.named = vec![named.clone()];
    assert_eq!(
        opts.hdr_request("DP-1"),
        Request::On,
        "output hdr = yes beats --hdr off"
    );
    assert_eq!(
        opts.hdr_request("HDMI-A-1"),
        Request::Off,
        "other outputs follow the flag"
    );

    named.hdr = Some(wm_core::config::HdrMode::Off);
    opts.named = vec![named];
    opts.hdr_flag = Some(true);
    assert_eq!(
        opts.hdr_request("DP-1"),
        Request::Off,
        "output hdr = no beats --hdr on"
    );
    opts.hdr_flag = None;
    assert_eq!(opts.hdr_request("DP-1"), Request::Off);
}

#[test]
fn auto_enables_hdr_for_pq_edid() {
    let plan = plan(Request::Auto, Some(&mut caps(Some(5))), &props(), &FORMATS);
    let hdr = plan.hdr.as_ref().expect("PQ display gets HDR");
    assert_eq!(hdr.format, drm::XR30);
    let text = plan.describe();
    assert!(text.starts_with("HDR on: format=XR30"), "{text}");
    assert!(
        text.contains("HDR_OUTPUT_METADATA=blob(0000000002"),
        "{text}"
    );
    assert!(text.contains("Colorspace: 0 -> 9"), "{text}");
    assert!(text.contains("max bpc: 8 -> 10"), "{text}");
    assert_eq!(
        plan.values(true),
        "HDR_OUTPUT_METADATA: 0 -> 0, Colorspace: 9 -> 0, max bpc: 10 -> 8"
    );
}

/// Mastering peak, MaxCLL and MaxFALL of the infoframe in `metadata`.
fn light_levels(metadata: &[u8; 32]) -> (u16, u16, u16) {
    let word = |at: usize| u16::from_ne_bytes([metadata[at], metadata[at + 1]]);

    (word(22), word(26), word(28))
}

#[test]
fn metadata_carries_the_edid_average_as_every_level() {
    // EDID luminance codes 0x60 / 0x50 are 400 and about 283 nits.
    let plan = plan(Request::Auto, Some(&mut caps(Some(5))), &props(), &FORMATS);
    let hdr = plan.hdr.as_ref().unwrap();

    assert_eq!(
        light_levels(&hdr.metadata),
        (283, 283, 283),
        "average, not the peak"
    );
    assert_eq!((hdr.white, hdr.white_source.as_str()), (283, "edid"));
    assert!(
        plan.describe().contains("reference_white=283 (edid)"),
        "{}",
        plan.describe()
    );

    let overrides = Overrides {
        reference_white_nits: Some(250.),
        ..Overrides::default()
    };

    let mut caps = caps(Some(5));
    let plan = ConnectorPlan::new(
        Request::Auto,
        Some(&mut caps),
        &props(),
        &FORMATS,
        &overrides,
        100,
    );
    let hdr = plan.hdr.as_ref().unwrap();

    assert_eq!(
        light_levels(&hdr.metadata),
        (283, 283, 283),
        "the config white leaves the average alone"
    );
    assert_eq!(hdr.white_source.as_str(), "config");
}

#[test]
fn auto_stays_sdr_without_pq_or_edid() {
    for (caps, expect) in [
        (Some(caps(Some(1))), "EDID lacks PQ static metadata type 1"),
        (Some(caps(None)), "no HDR EDID block"),
        (None, "no HDR EDID block"),
    ] {
        let mut caps = caps;
        let text = reason(Request::Auto, caps.as_mut(), &props(), &FORMATS);
        assert_eq!(text, format!("HDR not used (auto): {expect}"));
    }
}

#[test]
fn malformed_base_edids_do_not_parse() {
    let good = edid(Some(5));
    let mut bad_header = good.clone();
    bad_header[0] = 1;

    for bytes in [vec![], good[..100].to_vec(), bad_header] {
        assert!(stilra_display::parse(&bytes).is_err());
    }
}

#[test]
fn missing_props_bpc_and_format_fall_back_with_reason() {
    for key in [drm::HDR_OUTPUT_METADATA, drm::COLORSPACE, drm::MAX_BPC] {
        let mut p = props();
        p.remove(key);
        let text = reason(Request::On, Some(&mut caps(Some(5))), &p, &FORMATS);
        assert_eq!(
            text,
            format!("HDR requested but SDR fallback: missing {key}")
        );
    }

    let mut p = props();
    p.get_mut(drm::MAX_BPC).unwrap().values = vec![6, 8];
    let text = reason(Request::On, Some(&mut caps(Some(5))), &p, &FORMATS);
    assert!(text.ends_with("max bpc lacks 10 bpc"), "{text}");

    let mut p = props();
    p.get_mut(drm::COLORSPACE).unwrap().enums.pop();
    let text = reason(Request::On, Some(&mut caps(Some(5))), &p, &FORMATS);
    assert!(text.ends_with("missing BT2020_RGB"), "{text}");

    let text = reason(
        Request::On,
        Some(&mut caps(Some(5))),
        &props(),
        &FORMATS[..1],
    );
    assert!(text.ends_with("no XR30 primary plane format"), "{text}");
}

#[test]
fn off_requests_nothing() {
    let plan = plan(Request::Off, Some(&mut caps(Some(5))), &props(), &FORMATS);
    assert!(plan.hdr.is_none());
    assert!(plan.describe().starts_with("HDR off: "));
}

/// The dry-run path: a saved snapshot with a PQ EDID and no flag requests HDR.
#[test]
fn snapshot_without_flag_commits_hdr_values() {
    let dir = std::env::temp_dir().join(format!("wm-hdr-snapshot-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("edid"), edid(Some(5))).unwrap();
    std::fs::write(
        dir.join("properties"),
        concat!(
            "formats XR24 XR30\nHDR_OUTPUT_METADATA 10 0\n",
            "Colorspace 11 0 BT2020_RGB 9\nmax_bpc 12 8 6 12\n",
        ),
    )
    .unwrap();
    let loaded = snapshot::load(&dir);
    std::fs::remove_dir_all(&dir).unwrap();
    let (mut caps, props, formats) = loaded.unwrap();
    let request = Options::default().hdr_request("snapshot");
    assert_eq!(request, Request::Auto);
    let text = plan(request, Some(&mut caps), &props, &formats).describe();
    assert!(text.starts_with("HDR on: format=XR30"), "{text}");
    assert!(
        text.contains("Colorspace: 0 -> 9, max bpc: 8 -> 10"),
        "{text}"
    );
}

/// A snapshot yields the same report keys as the live compositor, EDID fields included.
#[test]
fn snapshot_report_has_every_field() {
    let dir = std::env::temp_dir().join(format!("wm-hdr-report-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("edid"), edid(Some(5))).unwrap();
    std::fs::write(
        dir.join("properties"),
        concat!(
            "formats XR24 XR30\nHDR_OUTPUT_METADATA 10 0\n",
            "Colorspace 11 0 BT2020_RGB 9\nmax_bpc 12 8 6 12\n",
        ),
    )
    .unwrap();
    let (mut caps, props, formats) = snapshot::load(&dir).unwrap();
    let color = plan(Request::Auto, Some(&mut caps), &props, &formats);
    let text = snapshot::report_text(&dir, "snapshot", &props, &color, &Options::default());
    std::fs::remove_dir_all(&dir).unwrap();

    for key in [
        "pnp-id: ",
        "product-code: ",
        "serial: ",
        "name: ",
        "edid-hex: ",
        "hdr-block-raw: 06",
        "frame-average-raw: ",
        "colorimetry-bits: ",
        "displayid-luminance: ",
        "edid-primaries: ",
        "gamut-validation: ",
        "Colorspace=",
        "max bpc=",
        "infoframe-bytes: ",
        "infoframe: eotf=2",
        "framebuffer-format: XR30",
        "white: ",
        "gamut: ",
        "metadata-mode: Average",
        "decision: HDR",
        "fallback-reason: -",
        "ddc: -",
    ] {
        assert!(text.contains(key), "{key}\n{text}");
    }
}
