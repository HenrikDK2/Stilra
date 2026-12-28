//! Epoch freshness tests for `Readback` and `Renderer::finish_capture` without Vulkan hardware.
use super::mock::mock_renderer;
use super::*;
use wm_core_api::layout::Rect;
use wm_core_api::pixels::PixelStorage;

#[test]
fn output_readback_records_completed_epoch_and_rejects_bumped_epoch() {
    let mut renderer = mock_renderer(4, 4, 0xAB);
    let bounds = Rect::new(0, 0, 4, 4);
    let mut frame = PixelStorage::default();
    let mut hdr_bytes = Vec::new();

    renderer
        .capture
        .record(Some(std::iter::once(bounds)), bounds, true, Some(1));
    assert_eq!(renderer.capture.completed_epoch(), None);

    renderer
        .finish_capture(CaptureTargets {
            reads_frame: true,
            size: (4, 4),
            drawn: (4, 4),
            frame: &mut frame,
            hdr_bytes: &mut hdr_bytes,
            stream: None,
        })
        .unwrap();
    assert_eq!(renderer.capture.completed_epoch(), Some(1));
    assert!(frame.iter().all(|&b| b == 0xAB));

    // A bumped epoch (e.g. new capture, exclusion, lock) does not match until recomposed.
    assert_ne!(renderer.capture.completed_epoch(), Some(2));
    renderer
        .capture
        .record(Some(std::iter::once(bounds)), bounds, true, Some(2));
    renderer
        .finish_capture(CaptureTargets {
            reads_frame: true,
            size: (4, 4),
            drawn: (4, 4),
            frame: &mut frame,
            hdr_bytes: &mut hdr_bytes,
            stream: None,
        })
        .unwrap();
    assert_eq!(renderer.capture.completed_epoch(), Some(2));
}

#[test]
fn empty_dirty_compose_never_marks_new_epoch_complete_but_preserves_existing() {
    let mut renderer = mock_renderer(4, 4, 0xCC);
    let bounds = Rect::new(0, 0, 4, 4);
    let mut frame = PixelStorage::default();
    let mut hdr_bytes = Vec::new();

    // Empty-dirty compose with reads_frame=true must NOT populate an unpopulated epoch.
    renderer
        .capture
        .record(Some(std::iter::empty()), bounds, true, Some(1));
    renderer
        .finish_capture(CaptureTargets {
            reads_frame: true,
            size: (4, 4),
            drawn: (4, 4),
            frame: &mut frame,
            hdr_bytes: &mut hdr_bytes,
            stream: None,
        })
        .unwrap();
    assert_eq!(renderer.capture.completed_epoch(), None);

    // Complete epoch 1 with real damage.
    renderer
        .capture
        .record(Some(std::iter::once(bounds)), bounds, true, Some(1));
    renderer
        .finish_capture(CaptureTargets {
            reads_frame: true,
            size: (4, 4),
            drawn: (4, 4),
            frame: &mut frame,
            hdr_bytes: &mut hdr_bytes,
            stream: None,
        })
        .unwrap();
    assert_eq!(renderer.capture.completed_epoch(), Some(1));

    // Another empty-dirty compose at epoch 1 keeps completed_epoch intact,
    // and at epoch 2 does not mark epoch 2 complete.
    for epoch in [1, 2] {
        renderer
            .capture
            .record(Some(std::iter::empty()), bounds, true, Some(epoch));
        renderer
            .finish_capture(CaptureTargets {
                reads_frame: true,
                size: (4, 4),
                drawn: (4, 4),
                frame: &mut frame,
                hdr_bytes: &mut hdr_bytes,
                stream: None,
            })
            .unwrap();
        assert_eq!(renderer.capture.completed_epoch(), Some(1));
    }
}

#[test]
fn window_only_compose_marks_epoch_and_non_capture_or_invalidation_clears_it() {
    let mut renderer = mock_renderer(4, 4, 0x11);
    let bounds = Rect::new(0, 0, 4, 4);
    let mut frame = PixelStorage::default();
    let mut hdr_bytes = Vec::new();

    renderer
        .capture
        .record(None::<std::iter::Empty<Rect>>, bounds, true, Some(5));
    renderer
        .finish_capture(CaptureTargets {
            reads_frame: false,
            size: (4, 4),
            drawn: (4, 4),
            frame: &mut frame,
            hdr_bytes: &mut hdr_bytes,
            stream: None,
        })
        .unwrap();
    assert_eq!(renderer.capture.completed_epoch(), Some(5));

    // Non-capture compose clears completed_epoch.
    renderer
        .capture
        .record(None::<std::iter::Empty<Rect>>, bounds, false, None);
    assert_eq!(renderer.capture.completed_epoch(), None);

    // Output readback error must not update completed_epoch; invalidation clears it.
    renderer.canvas.fail_output = true;
    renderer
        .capture
        .record(Some(std::iter::once(bounds)), bounds, true, Some(6));
    assert!(
        renderer
            .finish_capture(CaptureTargets {
                reads_frame: true,
                size: (4, 4),
                drawn: (4, 4),
                frame: &mut frame,
                hdr_bytes: &mut hdr_bytes,
                stream: None,
            })
            .is_err()
    );
    assert_eq!(renderer.capture.completed_epoch(), None);

    renderer.canvas.fail_output = false;
    renderer
        .capture
        .record(Some(std::iter::once(bounds)), bounds, true, Some(6));
    renderer
        .finish_capture(CaptureTargets {
            reads_frame: true,
            size: (4, 4),
            drawn: (4, 4),
            frame: &mut frame,
            hdr_bytes: &mut hdr_bytes,
            stream: None,
        })
        .unwrap();
    assert_eq!(renderer.capture.completed_epoch(), Some(6));

    renderer.capture.invalidate_completed();
    assert_eq!(renderer.capture.completed_epoch(), None);
}
