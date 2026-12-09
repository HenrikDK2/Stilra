//! Runtime `hdr metadata` variants: the decoded InfoFrame values and the restore.
use super::*;
use crate::backend::kms::plan::hdr::MetadataMode::{self, Capped, Content, None as Unknown};

/// `(mastering max, mastering min, MaxCLL, MaxFALL)` of a blob.
fn levels(blob: &[u8; 32]) -> (u16, u16, u16, u16) {
    let word = |at: usize| u16::from_ne_bytes([blob[at], blob[at + 1]]);

    (word(22), word(24), word(26), word(28))
}

fn plan_with(brightness: u8) -> ConnectorPlan {
    ConnectorPlan::new(
        Request::Auto,
        Some(&mut caps(Some(5))),
        &props(),
        &FORMATS,
        &Overrides::default(),
        brightness,
    )
}

#[test]
fn variants_commit_the_expected_levels() {
    let plan = plan_with(100);
    let hdr = plan.hdr.as_ref().unwrap();
    let at = |mode: MetadataMode, white| levels(&hdr.metadata_variant(mode, white).unwrap());

    assert_eq!(
        at(Content, 300),
        (283, 630, 283, 283),
        "static EDID average"
    );
    assert_eq!(
        at(Content, 80),
        (283, 630, 283, 283),
        "does not follow the white"
    );
    assert_eq!(at(Unknown, 300), (400, 630, 0, 0), "unknown light levels");
    assert_eq!(at(Capped, 300), (300, 630, 300, 300), "white everywhere");
    assert_eq!(at(Capped, 80), (80, 630, 80, 80));
}

#[test]
fn capped_follows_the_brightness_percentage() {
    let plan = plan_with(50);
    let hdr = plan.hdr.as_ref().unwrap();
    let capped = hdr.metadata_variant(Capped, 300).unwrap();

    assert_eq!(levels(&capped), (150, 630, 150, 150));
    assert_eq!(
        levels(&hdr.metadata_variant(Content, 300).unwrap()).3,
        283,
        "the average does not follow the brightness; capped does"
    );
}

#[test]
fn capped_never_masters_below_the_minimum() {
    let plan = plan_with(100);
    let blob = plan
        .hdr
        .as_ref()
        .unwrap()
        .metadata_variant(Capped, 1)
        .unwrap();

    assert_eq!(levels(&blob), (1, 630, 1, 1));
}

/// Going back to `content` yields the planned bytes exactly.
#[test]
fn content_restores_the_planned_blob() {
    let plan = plan_with(100);
    let hdr = plan.hdr.as_ref().unwrap();

    assert_ne!(
        hdr.metadata_variant(Unknown, hdr.white).unwrap(),
        hdr.metadata
    );

    assert_eq!(
        hdr.metadata_variant(Content, hdr.white).unwrap(),
        hdr.metadata
    );
}

#[test]
fn unknown_config_levels_stay_unknown_in_content() {
    let unknown = Overrides {
        unknown_light_levels: true,
        ..Overrides::default()
    };

    let plan = ConnectorPlan::new(
        Request::Auto,
        Some(&mut caps(Some(5))),
        &props(),
        &FORMATS,
        &unknown,
        100,
    );
    let hdr = plan.hdr.unwrap();

    assert_eq!(
        hdr.metadata_variant(Content, 300).unwrap(),
        hdr.metadata_variant(Unknown, 300).unwrap()
    );
}
