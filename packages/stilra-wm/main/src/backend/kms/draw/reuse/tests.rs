use super::fake::{self, CONNECTOR, CRTC, Commit, Driver, Fake, PLANE};
use super::*;

const PQ: [u8; 4] = [0, 0, 2, 0];
const BT2020: (u64, u64) = (9, 10);
const SDR: (u64, u64) = (0, 16);

struct Desired {
    mode: Vec<u8>,
    metadata: Option<Vec<u8>>,
    color: (u64, u64),
    vrr: bool,
}

fn hdr(hz: u32) -> Desired {
    Desired {
        mode: fake::mode(hz),
        metadata: Some(PQ.to_vec()),
        color: BT2020,
        vrr: false,
    }
}

/// The full initial request of a fresh session, with its own blobs (as `Prepared`).
fn session(device: &Fake, desired: &Desired) -> (Route, fake::Request) {
    let route = Route {
        crtc: CRTC,
        connector: CONNECTOR,
        mode: device.create(desired.mode.clone()),
        hdr: desired
            .metadata
            .clone()
            .map_or(0, |bytes| device.create(bytes)),
    };
    let request = [
        (CRTC, "ACTIVE", 1),
        (CRTC, "MODE_ID", route.mode.into()),
        (CRTC, drm::VRR_ENABLED, desired.vrr.into()),
        (CONNECTOR, "CRTC_ID", CRTC.into()),
        (CONNECTOR, drm::COLORSPACE, desired.color.0),
        (CONNECTOR, drm::MAX_BPC, desired.color.1),
        (CONNECTOR, drm::HDR_OUTPUT_METADATA, route.hdr.into()),
        // Every session scans out its own framebuffer.
        (PLANE, "FB_ID", route.mode.into()),
    ]
    .into_iter()
    .map(|(object, key, value)| ((object, fake::id(key)), value))
    .collect();
    (route, request)
}

/// The draw path: keep the link, else the normal ALLOW_MODESET commit.
fn first(device: &Fake, desired: &Desired) -> bool {
    let (route, request) = session(device, desired);
    let link = keep(device, route, &request, (1, 0), |_, commit| commit());
    let kept = link == Link::Kept;
    if !kept {
        let flags = drm::PAGE_FLIP_EVENT | drm::ALLOW_MODESET;
        device.commit(&request, flags, 1).unwrap();
    }
    kept
}

fn applied(device: &Fake) -> Vec<Commit> {
    device
        .log
        .take()
        .into_iter()
        .filter(|commit| commit.accepted && commit.flags & drm::TEST_ONLY == 0)
        .collect()
}

fn flip(changed: &[&'static str]) -> Vec<Commit> {
    vec![Commit {
        flags: drm::PAGE_FLIP_EVENT,
        accepted: true,
        modeset: false,
        changed: changed.to_vec(),
    }]
}

#[stilra_unit::test]
fn the_same_hdr_configuration_changes_nothing_but_the_frame() {
    for driver in [Driver::Amdgpu, Driver::I915] {
        let device = Fake::new(driver, fake::mode(120), Some(PQ.to_vec()), BT2020);
        assert!(first(&device, &hdr(120)));
        assert_eq!(applied(&device), flip(&["FB_ID"]));
        assert_eq!(device.value(drm::COLORSPACE), 9);
    }
}

#[stilra_unit::test]
fn a_renamed_mode_with_equal_timing_is_kept() {
    let device = Fake::new(Driver::Amdgpu, fake::mode(120), Some(PQ.to_vec()), BT2020);
    let mut desired = hdr(120);
    desired.mode[36] = b'x';
    assert!(first(&device, &desired));
    assert_eq!(applied(&device), flip(&["FB_ID"]));
}

#[stilra_unit::test]
fn property_only_differences_commit_without_a_modeset() {
    let device = Fake::new(Driver::Amdgpu, fake::mode(120), Some(PQ.to_vec()), BT2020);
    let mut desired = hdr(120);
    desired.metadata = Some(vec![0, 0, 2, 1]);
    desired.vrr = true;
    assert!(first(&device, &desired));
    let changed = [drm::VRR_ENABLED, drm::HDR_OUTPUT_METADATA, "FB_ID"];
    assert_eq!(applied(&device), flip(&changed));
}

#[stilra_unit::test]
fn the_driver_still_decides_when_an_infoframe_change_needs_a_modeset() {
    let device = Fake::new(Driver::I915, fake::mode(120), Some(PQ.to_vec()), BT2020);
    let mut desired = hdr(120);
    desired.metadata = Some(vec![0, 0, 2, 1]);
    assert!(!first(&device, &desired));
    assert!(applied(&device)[0].modeset);
}

#[stilra_unit::test]
fn a_real_mode_change_still_modesets_without_asking() {
    let device = Fake::new(Driver::Amdgpu, fake::mode(60), Some(PQ.to_vec()), BT2020);
    assert!(!first(&device, &hdr(120)));
    let log = device.log.take();
    assert_eq!(log.len(), 1, "no doomed test commit");
    assert!(log[0].modeset);
    assert_eq!(device.value(drm::COLORSPACE), 9);
}

#[stilra_unit::test]
fn entering_hdr_from_a_restored_sdr_console_modesets() {
    let device = Fake::new(Driver::Amdgpu, fake::mode(120), None, SDR);
    assert!(!first(&device, &hdr(120)));
    assert!(applied(&device)[0].modeset);
}

#[stilra_unit::test]
fn resuming_or_replacing_an_unchanged_session_keeps_the_link() {
    let device = Fake::new(Driver::Amdgpu, fake::mode(120), None, SDR);
    assert!(!first(&device, &hdr(120)));
    device.log.take();
    // A VT return, a forced pause or an HDR replacement opens a new session on the link.
    for _ in 0..3 {
        assert!(first(&device, &hdr(120)));
        assert_eq!(applied(&device), flip(&["FB_ID"]));
    }
}

/// Greeter to desktop at the same HDR settings. Without the keeper, the greeter's exit
/// restores the console's SDR values (`Plan::restore_color`) and the desktop must
/// re-enter HDR: two modesets. A handoff leaves the link as the greeter ran it.
#[stilra_unit::test]
fn hdr_login_modesets_only_through_the_restored_console() {
    for handoff in [false, true] {
        let device = Fake::new(Driver::Amdgpu, fake::mode(120), None, SDR);
        assert!(!first(&device, &hdr(120)), "the greeter enters HDR");
        device.log.take();
        if !handoff {
            let restore = [
                (drm::COLORSPACE, SDR.0),
                (drm::MAX_BPC, SDR.1),
                (drm::HDR_OUTPUT_METADATA, 0),
            ]
            .map(|(key, value)| ((CONNECTOR, fake::id(key)), value));
            device
                .commit(&restore.into(), drm::ALLOW_MODESET, 0)
                .unwrap();
        }
        assert_eq!(first(&device, &hdr(120)), handoff);
        let modesets = applied(&device).iter().filter(|c| c.modeset).count();
        assert_eq!(modesets, if handoff { 0 } else { 2 });
    }
}

#[stilra_unit::test]
fn an_inactive_or_rerouted_link_takes_the_modeset_path() {
    for (key, value) in [("ACTIVE", 0), ("CRTC_ID", 0), ("link-status", 1)] {
        let device = Fake::new(Driver::Amdgpu, fake::mode(120), Some(PQ.to_vec()), BT2020);
        let object = if key == "ACTIVE" { CRTC } else { CONNECTOR };
        device
            .commit(
                &[((object, fake::id(key)), value)].into(),
                drm::ALLOW_MODESET,
                0,
            )
            .unwrap();
        device.log.take();
        let (route, request) = session(&device, &hdr(120));
        assert!(candidate(&device, route, &request).is_none(), "{key}");
    }
}

#[stilra_unit::test]
fn blob_identity_is_by_contents_and_missing_data_falls_back() {
    assert!(same_blob(0, 0, |_| unreachable!()));
    assert!(!same_blob(0, 1, |_| unreachable!()));
    assert!(!same_blob(1, 0, |_| unreachable!()));
    assert!(same_blob(7, 9, |_| Ok(vec![1, 2])));
    assert!(!same_blob(7, 9, |id| Ok(id.to_ne_bytes().to_vec())));
    assert!(!same_blob(7, 9, |_| Err(io::Error::other("stale"))));
}

#[stilra_unit::test]
fn only_a_successful_test_and_flip_skip_the_normal_modeset() {
    for fail in [Some(1), Some(2), None] {
        let mut calls = vec![];
        let link = submit((42, 0), |flags, seq| {
            calls.push((flags, seq));
            if Some(calls.len()) == fail {
                Err(io::Error::other("refused"))
            } else {
                Ok(())
            }
        });
        assert_eq!(link == Link::Kept, fail.is_none());
        let expected = [(drm::TEST_ONLY, 0), (drm::PAGE_FLIP_EVENT, 42)];
        assert_eq!(calls, &expected[..fail.unwrap_or(2)]);
    }
}

#[stilra_unit::test]
fn beside_other_monitors_a_busy_driver_is_asked_again_and_never_waited_for() {
    let busy = || io::Error::from_raw_os_error(frame_trace::EBUSY);
    let mut flags_seen = vec![];
    let mut answer = |queue, error: Option<io::Error>| {
        submit((7, queue), |flags, _| {
            flags_seen.push(flags);
            match (flags, &error) {
                (drm::TEST_ONLY, _) | (_, None) => Ok(()),
                (_, Some(error)) => Err(error.kind().into()),
            }
        })
    };
    assert_eq!(answer(drm::NONBLOCK, None), Link::Kept);
    // A refusal still needs a modeset.
    let refused = io::Error::from(io::ErrorKind::InvalidInput);
    assert_eq!(answer(drm::NONBLOCK, Some(refused)), Link::NeedsModeset);
    assert_eq!(flags_seen[1], drm::PAGE_FLIP_EVENT | drm::NONBLOCK);

    let test_passes = |flags, error: io::Error| {
        if flags == drm::TEST_ONLY {
            Ok(())
        } else {
            Err(error)
        }
    };
    let queued = submit((7, drm::NONBLOCK), |flags, _| test_passes(flags, busy()));
    assert_eq!(queued, Link::Busy);
    // Alone the commit waits by itself, so busy means something else.
    let alone = submit((7, 0), |flags, _| test_passes(flags, busy()));
    assert_eq!(alone, Link::NeedsModeset);
}
