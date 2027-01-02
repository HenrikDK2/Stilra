//! Regression tests for C6: stale scanout requests and closed fences across modesets.

use crate::output::output_size::display_replaced;
use crate::output::outputs::add_outputs;
use std::os::fd::AsRawFd;
use wm_backend_kms::scanout::session::{apply_with, reset_for_modeset};
use wm_core::layout::Rect;
use wm_gpu_frame::scanout::FakeDevice;
use wm_gpu_frame::scanout::Key;
use wm_gpu_frame::scanout::KmsScanoutState;
use wm_gpu_frame::scanout::MAX_PLANES;
use wm_gpu_frame::scanout::Scanout;
use wm_gpu_frame::scanout::device;
use wm_gpu_frame::scanout::fake_cursor::fake_cursor;
use wm_gpu_frame::scanout::fake_cursor::fake_cursor_attached;
use wm_gpu_frame::scanout::fake_cursor::move_fake_cursor_plane;
use wm_gpu_frame::scanout::refusal::ScanoutRefusalState as _;
use wm_gpu_frame::scanout::request::Assignment;
use wm_gpu_frame::scanout::request::Prop;
use wm_kms::planes::Format;
use wm_kms::planes::PlaneModel;
use wm_render::views::ViewsState as _;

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
        fake_cursor_attached(&state),
        "scan_out_fake() must preserve cursor plane assignments across committed() while fake is taken"
    );
    assert!(
        move_fake_cursor_plane(&mut state, Rect::new(10, 20, 64, 64)),
        "move_fake_cursor_plane() must update the retained cursor plane assignment"
    );
}

#[stilra_unit::test]
fn a_cursor_refused_on_the_second_monitor_uses_local_coordinates_and_detaches() {
    use std::io;
    use stilra_sys_vulkan::vk::ScanoutImage;
    use wm_gpu_frame::scanout::Device;
    use wm_gpu_frame::scanout::FbSource;

    struct RejectCursor {
        plane: u32,
        position: (Option<u64>, Option<u64>),
    }

    impl Device for RejectCursor {
        fn add_fb(&mut self, _: &FbSource<'_>) -> io::Result<u32> {
            unreachable!()
        }
        fn add_target(&mut self, _: &ScanoutImage, _: [u8; 4]) -> io::Result<u32> {
            unreachable!()
        }
        fn remove_fb(&mut self, _: u32) {
            unreachable!()
        }

        fn test(&mut self, request: &[Assignment]) -> io::Result<()> {
            let value = |prop| {
                request
                    .iter()
                    .find(|a| a.plane == self.plane && a.prop == prop)
                    .map(|a| a.value)
            };
            if value(Prop::FbId) != Some(0) {
                self.position = (value(Prop::CrtcX), value(Prop::CrtcY));
                return Err(io::Error::other("cursor refused"));
            }
            Ok(())
        }
    }

    let (harness, _client) = crate::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    add_outputs(&mut state, 1);
    display_replaced(&mut state, 1, (128, 96), 60_000);
    let ids = [state.outputs[0].id, state.outputs[1].id];
    let area = state.outputs[1].canvas;
    state.split_views(&ids);
    let hotspot = state.pointer.cursor.image().hotspot;
    state.pointer.hover.position = (
        f64::from(area.x + 30 + hotspot.0 as i32),
        f64::from(area.y + 22 + hotspot.1 as i32),
    );
    state.in_view(ids[1], |state| {
        let model: PlaneModel = "default".parse().unwrap();
        let scanout = Scanout::new(device::fake_planes(&model), 7, &model);
        let cursor = scanout.plane(wm_kms::planes::Slot::Cursor).unwrap().id;
        state.direct.scanout = Some(scanout);
        let mut rejecting = RejectCursor {
            plane: cursor,
            position: (None, None),
        };
        state.scan_out(&mut rejecting, Some(fake_cursor(state)));
        assert_eq!(rejecting.position, (Some(30), Some(22)));
        assert!(state.scanout_cursor_refused());
        assert!(!fake_cursor_attached(state));
    });
}
