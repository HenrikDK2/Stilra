use super::*;
use stilra_sys_display::drm::{self, Property};
use wm_kms_plan::plan::hdr::Request;

fn color(request: Request, bpc: u64) -> ConnectorPlan {
    let property = |id, value, values: &[u64], enums: &[(u64, &str)]| Property {
        id,
        value,
        flags: 0,
        values: values.to_vec(),
        enums: enums
            .iter()
            .map(|(value, name)| (*value, (*name).into()))
            .collect(),
    };
    let props = [
        (drm::HDR_OUTPUT_METADATA.into(), property(10, 0, &[], &[])),
        (
            drm::COLORSPACE.into(),
            property(11, 0, &[], &[(0, "Default"), (9, "BT2020_RGB")]),
        ),
        (drm::MAX_BPC.into(), property(12, bpc, &[6, 12], &[])),
    ]
    .into();
    let mut caps = stilra_display::Capabilities::default();
    ConnectorPlan::new(
        request,
        Some(&mut caps),
        &props,
        &[drm::XR30, wm_kms_plan::plan::FORMAT],
        &Default::default(),
        100,
    )
}

#[test]
fn committed_hdr_still_restores_after_sdr_is_prepared_or_refused() {
    let hdr = color(Request::On, 8);
    assert!(hdr.hdr.is_some());
    let mut sdr = color(Request::Off, 10);
    sdr.inherit_previous(&hdr);
    assert!(sdr.hdr.is_none());
    assert!(
        sdr.settings
            .iter()
            .all(|setting| setting.previous == setting.value)
    );

    for rejected in [false, true] {
        let mut restore = ColorRestore::default();
        restore.committed(&hdr, &Ok(()));
        if rejected {
            restore.committed(&sdr, &Err(io::Error::other("replacement rejected")));
        }
        let mut calls = 0;
        restore
            .restore(|| {
                calls += 1;
                Ok(())
            })
            .expect("the restore succeeds");
        assert_eq!(
            calls, 1,
            "the old hardware HDR still needs its inherited originals"
        );
        restore
            .restore(|| panic!("a successful restore clears the obligation"))
            .expect("the restore succeeds");
    }
}

#[test]
fn uncommitted_or_successfully_restored_sdr_needs_no_color_restore() {
    let hdr = color(Request::On, 8);
    let sdr = color(Request::Off, 8);
    let mut restore = ColorRestore::default();
    restore
        .restore(|| panic!("a fresh session has changed nothing"))
        .expect("the restore succeeds");
    restore.committed(&hdr, &Err(io::Error::other("initial modeset rejected")));
    restore
        .restore(|| panic!("a rejected first modeset has changed nothing"))
        .expect("the restore succeeds");
    restore.committed(&hdr, &Ok(()));
    restore.committed(&sdr, &Ok(()));
    restore
        .restore(|| panic!("the SDR commit already restored the originals"))
        .expect("the restore succeeds");
}

#[test]
fn changed_sdr_and_failed_restoration_keep_the_original_values_owned() {
    let sdr = color(Request::Off, 12);
    assert!(sdr.hdr.is_none());
    let mut restore = ColorRestore::default();
    restore.committed(&sdr, &Ok(()));
    assert!(
        restore
            .restore(|| Err(io::Error::other("restore rejected")))
            .is_err()
    );
    let mut calls = 0;
    restore
        .restore(|| {
            calls += 1;
            Ok(())
        })
        .expect("the restore succeeds");
    assert_eq!(calls, 1);
}

#[test]
fn metadata_written_before_a_modeset_preserves_the_restore_obligation() {
    let hdr = color(Request::On, 8);
    let sdr = color(Request::Off, 8);
    for previous_sdr in [false, true] {
        let mut restore = ColorRestore::default();
        if previous_sdr {
            restore.committed(&sdr, &Ok(()));
        }
        restore.committed(&hdr, &Err(io::Error::other("metadata write rejected")));
        restore
            .restore(|| panic!("a refused metadata write changed nothing"))
            .expect("the restore succeeds");
        // Metadata may commit before either the first or a replacement modeset.
        restore.committed(&hdr, &Ok(()));
        restore.committed(&hdr, &Err(io::Error::other("next metadata write rejected")));
        let mut calls = 0;
        restore
            .restore(|| {
                calls += 1;
                Ok(())
            })
            .expect("the restore succeeds");
        assert_eq!(
            calls, 1,
            "successful metadata still needs its inherited originals"
        );
    }
}

#[test]
fn an_inherited_link_is_restored_even_if_the_first_commit_fails() {
    let mut restore = ColorRestore::inherited();
    restore.committed(&color(Request::Off, 8), &Err(io::Error::other("refused")));
    let mut calls = 0;
    for _ in 0..2 {
        restore
            .restore(|| {
                calls += 1;
                Ok(())
            })
            .expect("the restore succeeds");
    }
    assert_eq!(calls, 1);
}
