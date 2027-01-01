#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::{Original, drm};
use crate::plan::hdr::{ConnectorPlan, Request};

const VALID: [u8; Original::SIZE] = [1, 9, 10, 8, 24, 0, 0, 0, 30, 0, 0, 0, 77, 0, 0, 0];

fn hdr_caps() -> stilra_display::Capabilities {
    let mut base = vec![0u8; 128];
    base[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
    base[8..10].copy_from_slice(&[0x04, 0x21]);
    base[18] = 1;
    base[19] = 4;
    base[126] = 1;
    // CTA-861 extension: BT2020RGB colorimetry + PQ static metadata type 1.
    let blocks: &[u8] = &[
        7 << 5 | 3,
        0x05,
        0x80,
        0,
        7 << 5 | 6,
        0x06,
        1 << 2,
        0x01,
        0x60,
        0x50,
        0x20,
    ];
    let mut cta = vec![0x02, 3, 0, 0];
    cta.extend_from_slice(blocks);
    cta[2] = cta.len() as u8;
    cta.resize(128, 0);
    for block in [&mut base, &mut cta] {
        let sum = block[..127].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        block[127] = 0u8.wrapping_sub(sum);
    }

    base.extend(cta);
    stilra_display::parse(&base).expect("valid HDR EDID")
}

fn hdr_props(colorspace: u64, metadata: u64, bpc: u64) -> drm::Properties {
    let prop = |id, value, values: &[u64], enums: &[(u64, &str)]| drm::Property {
        id,
        value,
        flags: 0,
        values: values.to_vec(),
        enums: enums.iter().map(|(v, n)| (*v, (*n).to_string())).collect(),
    };
    drm::Properties::from([
        ("CRTC_ID".to_string(), prop(1, 30, &[], &[])),
        (
            drm::COLORSPACE.to_string(),
            prop(2, colorspace, &[], &[(0, "Default"), (9, "BT2020_RGB")]),
        ),
        (
            drm::HDR_OUTPUT_METADATA.to_string(),
            prop(3, metadata, &[], &[]),
        ),
        (drm::MAX_BPC.to_string(), prop(4, bpc, &[6, 12], &[])),
    ])
}

#[test]
fn hdr_greeter_hands_off_from_already_hdr_connector_and_restores_sdr() {
    let props = hdr_props(9, 77, 10);
    let formats = [crate::plan::FORMAT, drm::XR30];
    let mut caps = hdr_caps();
    let greeter = ConnectorPlan::new(
        Request::Auto,
        Some(&mut caps),
        &props,
        &formats,
        &Default::default(),
        100,
    );
    assert!(greeter.hdr.is_some());

    let saved = Original::saved_bpc(&greeter, true).unwrap();
    assert_eq!(saved, 8);
    assert_eq!(Original::saved_bpc(&greeter, false).unwrap(), 8);

    let record = Original::from_properties(1, 24, 30, saved, &props).unwrap();
    assert_eq!(record.bytes(), VALID);

    let mut desktop_caps = hdr_caps();
    let mut desktop = ConnectorPlan::new(
        Request::Auto,
        Some(&mut desktop_caps),
        &props,
        &formats,
        &Default::default(),
        100,
    );
    let mut previous_metadata = Some(vec![1, 2, 3]);
    let mismatched = Original::from_properties(1, 24, 30, saved, &hdr_props(9, 78, 10)).unwrap();
    assert!(
        record
            .apply_if_live(mismatched, &mut desktop, &mut previous_metadata)
            .is_err()
    );
    assert!(previous_metadata.is_some());

    let live = Original::from_properties(1, 24, 30, saved, &props).unwrap();
    record
        .apply_if_live(live, &mut desktop, &mut previous_metadata)
        .unwrap();
    assert!(previous_metadata.is_none());
    let restored: Vec<_> = desktop
        .settings
        .iter()
        .map(|p| (p.id, p.previous))
        .collect();
    assert_eq!(restored, vec![(3, 0), (2, 0), (4, 8)]);
}

#[test]
fn hdr_greeter_from_untagged_sdr_preserves_prior_max_bpc() {
    let formats = [crate::plan::FORMAT, drm::XR30];
    for prior in [8u64, 10u64] {
        let props = hdr_props(0, 0, prior);
        let mut caps = hdr_caps();
        let greeter = ConnectorPlan::new(
            Request::Auto,
            Some(&mut caps),
            &props,
            &formats,
            &Default::default(),
            100,
        );
        assert!(greeter.hdr.is_some());
        assert_eq!(Original::saved_bpc(&greeter, false).unwrap(), prior as u8);
        assert_eq!(Original::saved_bpc(&greeter, true).unwrap(), 8);
    }

    // An SDR greeter still rejects any HDR-tagged connector or metadata blob.
    let sdr_on_hdr = ConnectorPlan::new(
        Request::Off,
        None,
        &hdr_props(9, 77, 10),
        &formats,
        &Default::default(),
        100,
    );
    assert!(sdr_on_hdr.hdr.is_none());
    assert!(Original::saved_bpc(&sdr_on_hdr, false).is_err());
    assert!(Original::saved_bpc(&sdr_on_hdr, true).is_err());

    let sdr_with_blob = ConnectorPlan::new(
        Request::Off,
        None,
        &hdr_props(0, 0, 8),
        &formats,
        &Default::default(),
        100,
    );
    assert!(Original::saved_bpc(&sdr_with_blob, true).is_err());
}
