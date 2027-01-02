pub(crate) use stilra_journey::testing::cursor::{cursor_state, present};
use stilra_sys_display::drm::FlipEvent;
use wm_backend_kms::timing::*;
use wm_render::frame_callbacks::FrameCallbacksState as _;

#[stilra_unit::test]
fn cursor_surface_callbacks_complete_on_kms_flip_and_vblank() {
    let event = FlipEvent {
        sequence: 1,
        seconds: 1,
        microseconds: 0,
        crtc: 0,
        user_data: 1,
        page_flip: true,
    };

    let (mut display, mut state, mut client) = cursor_state();
    submit(&mut state, None);
    assert_eq!(state.surfaces[0].frames.submitted, 1);
    assert_eq!(state.surfaces[1].frames.submitted, 0);
    complete(&mut state, &event, 60_000, false);
    assert_eq!(state.surfaces[0].frames.committed, 0);
    assert!(state.surfaces[0].frames.callbacks.is_empty());
    assert_eq!(state.surfaces[1].frames.committed, 1);
    client.assert_done(&mut display, &[0]);

    let (mut display, mut state, mut client) = cursor_state();
    let event = FlipEvent {
        page_flip: false,
        ..event
    };

    submit_callback_vblank(&mut state, None);
    assert_eq!(state.surfaces[0].frames.vblank, 1);
    assert_eq!(state.surfaces[1].frames.vblank, 0);
    complete_callback_vblank(&mut state, &event);
    assert_eq!(state.surfaces[0].frames.committed, 0);
    assert!(state.surfaces[0].frames.callbacks.is_empty());
    assert_eq!(state.surfaces[1].frames.committed, 1);
    client.assert_done(&mut display, &[0]);
}

#[stilra_unit::test]
fn callback_vblank_and_submit_reuse_precomputed_occlusion_without_rescanning() {
    use wm_core::layout::Rect;

    let (_display, mut state, _client) = cursor_state();
    state.pointer.cursor.source = None;

    for (index, surface) in state.surfaces.iter_mut().enumerate() {
        surface.rect = Some(Rect::new(0, 0, 16, 16));
        surface.image.w = 16;
        surface.image.h = 16;
        surface.image.alpha = false;
        surface.decoration.border = false;
        surface.order.layer = index as i8;
        surface.order.root = None;
    }

    let check = state
        .pending_callback_check()
        .expect("visible covering surface has callbacks");
    assert!(check.callbacks_only);
    assert_eq!(check.hidden.as_deref(), Some(&[state.surfaces[0].id][..]));

    // Clear cache before arming vblank; if `submit_callback_vblank` rescanned
    // `occluded_ids()`, the cache would be repopulated.
    state.callbacks.occlusion.cached.take();
    submit_callback_vblank(&mut state, check.hidden);
    assert!(!state.callbacks.occlusion.cached.borrow().is_some());
    assert_eq!(state.surfaces[0].frames.vblank, 0);
    assert_eq!(state.surfaces[1].frames.vblank, 1);

    // Same single-scan reuse when falling through to `timing::submit`.
    cancel_callback_vblank(&mut state);
    let check = state
        .pending_callback_check()
        .expect("visible covering surface still waiting");
    state.callbacks.occlusion.cached.take();
    submit(&mut state, check.hidden);
    assert!(!state.callbacks.occlusion.cached.borrow().is_some());
    assert_eq!(state.surfaces[0].frames.submitted, 0);
    assert_eq!(state.surfaces[1].frames.submitted, 1);
}
