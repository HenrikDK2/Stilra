//! Regression tests for C6: stale scanout requests and closed fences across modesets.

use super::{apply_with, reset_for_modeset};
use crate::{
    backend::kms::scanout::{
        FakeDevice, Key, MAX_PLANES, Scanout, device,
        request::{Assignment, Prop},
    },
    render::planes::{Format, PlaneModel},
};
use std::os::fd::AsRawFd;
use wm_core::layout::Rect;

fn staged_scanout(fake: Option<FakeDevice>) -> Box<Scanout> {
    let model: PlaneModel = "default".parse().unwrap();
    let mut scanout = match fake {
        Some(device) => Scanout::fake(device, &model),
        None => Scanout::new(device::fake_planes(&model), 7, &model),
    };
    let fence: std::os::fd::OwnedFd = stilra_sys::memory::anonymous_file().unwrap().into();
    let raw_fd = fence.as_raw_fd();
    scanout.fences.push(fence);
    scanout.request.push(Assignment {
        plane: 1,
        prop: Prop::FbId,
        value: 42,
    });
    scanout.request.push(Assignment {
        plane: 1,
        prop: Prop::InFenceFd,
        value: raw_fd as u64,
    });
    let mut keys = [None; MAX_PLANES];
    keys[0] = Some(Key {
        plane: 1,
        surface: None,
        format: Format::linear(b"XR24"),
        source: Rect::new(0, 0, 64, 32),
        destination: Rect::new(0, 0, 64, 32),
    });
    scanout.tested = Some(keys);
    scanout
}

#[stilra_unit::test]
fn real_kms_committed_clears_request_alongside_fences() {
    let mut scanout = staged_scanout(None);
    assert!(!scanout.request().is_empty());
    assert!(!scanout.fences.is_empty());

    scanout.committed();

    assert!(
        scanout.request().is_empty(),
        "real KMS committed() must not retain stale FB_ID/IN_FENCE_FD assignments"
    );
    assert!(scanout.fences.is_empty());
}

#[stilra_unit::test]
fn fake_device_committed_keeps_request_for_headless_cursor_moves() {
    let device: FakeDevice = "default".parse().unwrap();
    let mut scanout = staged_scanout(Some(device));

    scanout.committed();

    assert!(
        !scanout.request().is_empty(),
        "fake-clock headless mode still reads cursor plane assignments after committed()"
    );
    assert!(scanout.fences.is_empty());
}

#[stilra_unit::test]
fn modeset_reset_clears_request_fences_tested_and_scanned_out() {
    let (harness, _client) = crate::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    state.direct.scanout = Some(staged_scanout(None));
    let mut scanned_out = true;

    reset_for_modeset(&mut state, &mut scanned_out);

    let scanout = state.direct.scanout.as_ref().unwrap();
    assert!(scanout.request().is_empty());
    assert!(scanout.fences.is_empty());
    assert!(scanout.tested.is_none());
    assert!(!scanned_out);
}

#[stilra_unit::test]
fn modeset_skips_scanout_apply_even_with_staged_request() {
    let (harness, _client) = crate::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    state.direct.scanout = Some(staged_scanout(None));

    let mut applied = Vec::new();
    apply_with(&state, true, |req| {
        applied.extend_from_slice(req);
        Ok(())
    })
    .unwrap();
    assert!(
        applied.is_empty(),
        "modeset commits must not merge scanout.request onto initial"
    );

    apply_with(&state, false, |req| {
        applied.extend_from_slice(req);
        Ok(())
    })
    .unwrap();
    assert_eq!(applied.len(), 2, "normal flips still apply scanout.request");
}

#[stilra_unit::test]
fn scan_out_fake_preserves_cursor_plane_for_move_fake_cursor_plane() {
    let (harness, _client) = crate::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    let model: PlaneModel = "default".parse().unwrap();
    let device: FakeDevice = "default".parse().unwrap();
    state.direct.scanout = Some(Scanout::fake(device, &model));

    state.scan_out_fake();

    assert!(
        state.fake_cursor_attached(),
        "scan_out_fake() must preserve cursor plane assignments across committed() while fake is taken"
    );
    assert!(
        state.move_fake_cursor_plane(Rect::new(10, 20, 64, 64)),
        "move_fake_cursor_plane() must update the retained cursor plane assignment"
    );
}
