//! Display power steps, and the commits they make on a fake KMS device.

use super::{Power, Step, sleep};
use crate::backend::kms::draw::reuse::{
    Device, Link, Route,
    fake::{self, CONNECTOR, CRTC, Driver, Fake, PLANE},
    keep,
};
use stilra_sys_display::drm;

const PQ: [u8; 4] = [0, 0, 2, 0];
const BT2020: (u64, u64) = (9, 10);

#[stilra_unit::test]
fn power_goes_off_only_after_the_black_frame_settles_and_holds_until_wake() {
    let mut power = Power::default();
    // Still presenting: a lit output, or black with a flip in flight.
    assert_eq!(power.step(false, true, 0), Step::Run);
    assert_eq!(power.step(true, false, 0), Step::Run);
    assert_eq!(power.step(true, true, 0), Step::Off);
    power.powered_off(true);

    // Off: no draw at all, whatever damage or callbacks arrive.
    for _ in 0..3 {
        assert_eq!(power.step(true, true, 0), Step::Hold);
    }

    assert_eq!(power.step(false, true, 0), Step::Wake);
    assert!(power.woke());
    assert!(!power.off());
    assert_eq!(power.step(false, true, 0), Step::Run);
}

#[stilra_unit::test]
fn a_refused_power_off_keeps_black_until_the_next_blank() {
    let mut power = Power::default();
    assert_eq!(power.step(true, true, 0), Step::Off);
    power.powered_off(false);
    assert_eq!(power.step(true, true, 0), Step::Run, "no retry every draw");
    assert_eq!(power.step(false, true, 0), Step::Run);
    assert_eq!(power.step(true, true, 0), Step::Off);
}

#[stilra_unit::test]
fn a_wake_without_its_connector_retries_later_or_on_a_uevent() {
    let mut power = Power::default();
    power.powered_off(true);
    assert_eq!(power.step(false, true, 10), Step::Wake);
    power.wake_refused(10, true);
    assert!(!power.woke(), "the CRTC stays off");
    assert_eq!(power.step(false, true, 11), Step::Hold);
    assert_eq!(power.step(false, true, 10 + super::RETRY_NS), Step::Wake);
    power.wake_refused(20, true);
    power.retry_at = None; // a DRM uevent
    assert_eq!(power.step(false, true, 21), Step::Wake);
    assert!(power.woke());
}

#[stilra_unit::test]
fn a_lost_link_is_trained_by_the_next_frame() {
    let mut power = Power::default();
    assert_eq!(power.step(false, true, 0), Step::Run);
    power.lost_link();
    assert_eq!(power.step(false, true, 1), Step::Wake);
    assert!(power.waking, "the modeset resets the link status");
    // A driver that cannot do it yet is asked again.
    power.wake_refused(1, true);
    assert_eq!(power.step(false, true, 2), Step::Hold);
    assert_eq!(power.step(false, true, 1 + super::RETRY_NS), Step::Wake);
    assert!(power.woke());
    assert_eq!(power.step(false, true, 3 + super::RETRY_NS), Step::Run);
}

#[stilra_unit::test]
fn only_a_connected_monitor_that_keeps_refusing_is_hopeless() {
    let mut power = Power::default();
    power.powered_off(true);
    let refuse = |power: &mut Power, gone, times: u64| {
        for now in 0..times {
            let now = now * super::RETRY_NS;
            assert_eq!(power.step(false, true, now), Step::Wake);
            power.wake_refused(now, gone);
        }
    };

    // One that is slow to return from standby has its own time.
    refuse(&mut power, true, 10);
    assert!(!power.hopeless());
    power.retry_at = None;
    refuse(&mut power, false, 2);
    assert!(!power.hopeless());
    power.retry_at = None;
    refuse(&mut power, false, 1);
    assert!(power.hopeless());

    power.retry_at = None;
    assert_eq!(power.step(false, true, 0), Step::Wake);
    assert!(power.woke());
    assert!(!power.hopeless());
}

/// The full modeset request of the running session: the mode, VRR, color signalling,
/// HDR metadata and the frame (as `Prepared` builds it).
fn session(device: &Fake, vrr: bool) -> (Route, fake::Request) {
    let route = Route {
        crtc: CRTC,
        connector: CONNECTOR,
        mode: device.create(fake::mode(120)),
        hdr: device.create(PQ.to_vec()),
    };
    let request = [
        (CRTC, "ACTIVE", 1),
        (CRTC, "MODE_ID", route.mode.into()),
        (CRTC, drm::VRR_ENABLED, vrr.into()),
        (CONNECTOR, "CRTC_ID", CRTC.into()),
        (CONNECTOR, drm::COLORSPACE, BT2020.0),
        (CONNECTOR, drm::MAX_BPC, BT2020.1),
        (CONNECTOR, drm::HDR_OUTPUT_METADATA, route.hdr.into()),
        (PLANE, "FB_ID", 8),
    ]
    .into_iter()
    .map(|(object, key, value)| ((object, fake::id(key)), value))
    .collect();
    (route, request)
}

fn lit(vrr: bool) -> (Fake, Route, fake::Request) {
    let device = Fake::new(Driver::Amdgpu, fake::mode(120), Some(PQ.to_vec()), BT2020);
    let (route, request) = session(&device, vrr);
    device
        .commit(&request, drm::PAGE_FLIP_EVENT | drm::ALLOW_MODESET, 1)
        .unwrap();
    device.log.take();
    (device, route, request)
}

/// The wake path of `draw`: the kept link is refused, the full modeset commits.
fn wake(device: &Fake, route: Route, request: &fake::Request) {
    let link = keep(device, route, request, (2, 0), |_, commit| commit());
    assert_eq!(link, Link::NeedsModeset);
    device
        .commit(request, drm::PAGE_FLIP_EVENT | drm::ALLOW_MODESET, 2)
        .unwrap();
}

#[stilra_unit::test]
fn screen_off_commits_active_zero_and_keeps_the_programmed_mode() {
    let (device, ..) = lit(true);
    let mode = device.value("MODE_ID");
    sleep(&device, CRTC, fake::id("ACTIVE"), 0).unwrap();
    let log = device.log.take();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].flags, drm::ALLOW_MODESET, "blocking, no flip event");
    assert_eq!(log[0].changed, ["ACTIVE"]);
    assert_eq!(device.value("ACTIVE"), 0);
    assert_eq!(device.value("MODE_ID"), mode);
    assert_eq!(device.value("FB_ID"), 8, "the black frame stays attached");
}

#[stilra_unit::test]
fn wake_modesets_active_with_vrr_hdr_and_a_new_frame() {
    let (device, route, mut request) = lit(true);
    sleep(&device, CRTC, fake::id("ACTIVE"), 0).unwrap();
    // The modeset frame is a newly composed buffer.
    request.insert((PLANE, fake::id("FB_ID")), 9);
    device.log.take();
    wake(&device, route, &request);
    let applied: Vec<_> = device
        .log
        .take()
        .into_iter()
        .filter(|commit| commit.accepted && commit.flags & drm::TEST_ONLY == 0)
        .collect();
    assert_eq!(applied.len(), 1);
    assert!(applied[0].modeset);
    assert_eq!(device.value("ACTIVE"), 1);
    assert_eq!(device.value(drm::VRR_ENABLED), 1);
    assert_eq!(device.value(drm::HDR_OUTPUT_METADATA), u64::from(route.hdr));
    assert_eq!(device.value(drm::COLORSPACE), BT2020.0);
    assert_eq!(device.value("FB_ID"), 9);
}

#[stilra_unit::test]
fn wake_after_a_standby_hotplug_retrains_a_bad_link() {
    let (device, route, mut request) = lit(false);
    sleep(&device, CRTC, fake::id("ACTIVE"), 0).unwrap();
    // The sink dropped and returned in standby: the kernel marked the link bad.
    let bad = [((CONNECTOR, fake::id(drm::LINK_STATUS)), 1)].into();
    device.commit(&bad, drm::ALLOW_MODESET, 0).unwrap();
    super::retrain_with(&device, CONNECTOR, &mut request).unwrap();
    wake(&device, route, &request);
    assert_eq!(device.value(drm::LINK_STATUS), 0);
    assert_eq!(device.value("ACTIVE"), 1);
    assert_eq!(
        device.value("CRTC_ID"),
        u64::from(CRTC),
        "same connector route"
    );
}

#[stilra_unit::test]
fn wake_refusal_recovers_for_disconnected_and_transient_driver_errors() {
    let (harness, _client) = crate::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    let mut power = Power::default();

    // Non-wake modesets are not intercepted so ordinary HDR/cursor fallbacks still run.
    let busy = std::io::Error::from_raw_os_error(16);
    assert!(!super::record_wake_refusal(
        &mut power, &mut state, 100, false, &busy
    ));

    // A wake that fails with EBUSY/EACCES/EINVAL while the connector still reports
    // connected must defer and schedule a retry instead of propagating a fatal error.
    power.powered_off(true);
    for (index, (gone, code)) in [(false, 16), (false, 13), (false, 22), (true, 22)]
        .into_iter()
        .enumerate()
    {
        let now = 1_000 + index as u64 * super::RETRY_NS;
        assert_eq!(power.step(false, true, now), Step::Wake);
        let error = std::io::Error::from_raw_os_error(code);
        assert!(super::record_wake_refusal(
            &mut power, &mut state, now, gone, &error
        ));
        assert!(power.off(), "CRTC stays off until a wake commit lands");
        assert_eq!(power.retry_at(), Some(now + super::RETRY_NS));
        assert_eq!(power.step(false, true, now + 1), Step::Hold);
    }

    // Once the retry window elapses and the commit lands, power transitions cleanly on.
    let retry = power.retry_at().unwrap();
    assert_eq!(power.step(false, true, retry), Step::Wake);
    assert!(power.woke());
    assert!(!power.off());
    assert_eq!(power.retry_at(), None);
}

#[stilra_unit::test]
fn returning_to_dark_clears_a_pending_wake_and_retry_deadline() {
    let mut power = Power::default();
    power.powered_off(true);
    assert_eq!(power.step(false, true, 10), Step::Wake);
    power.wake_refused(10, true);
    assert_eq!(power.retry_at(), Some(10 + super::RETRY_NS));
    assert_eq!(power.step(true, true, 15), Step::Hold);
    assert_eq!(power.retry_at(), None);
    assert!(!power.woke());
    assert_eq!(power.step(false, true, 16), Step::Wake);
}
