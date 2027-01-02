use stilra_sys::event::Poll;
use stilra_sys::eventfd::EventFd;
use wm::testing::internals::output::output_size::display_replaced;
use wm::testing::scene::Scene;
use wm_capture_ops::flush::FlushCaptures as _;
use wm_capture_ops::lifecycle::CaptureLifecycle as _;
use wm_core::layout::Rect;
use wm_gpu_frame::dumb::GpuDumbState;
use wm_gpu_frame::lost::GpuLostPeerState as _;
use wm_render::gpu_capture::CaptureStateOps as _;
use wm_render::views::ViewsState as _;
use wm_render::views::frame::ViewsFrameState as _;
use wm_scene::underlay::UnderlayState as _;
use wm_state::State;
use wm_window::outputs::add_outputs;

/// There is one command slot: a monitor whose turn comes while the frame of another one
/// still runs keeps its damage, and the loop is woken when the slot is free.
#[stilra_unit::test]
fn a_monitor_waits_for_the_running_frame_of_another() {
    let mut scene = Scene::new(0);
    let state = &mut scene.state;
    add_outputs(state, 1);
    display_replaced(state, 1, (64, 48), 60_000);
    let Ok(renderer) = wm_gpu::options::Selection::Vulkan.open("headless", (64, 48)) else {
        return eprintln!("skipped: no Vulkan device");
    };

    state.render.gpu = Some(wm_state::GpuRenderer::new(renderer));
    state.split_views(&[1, 2]);
    let poll = Poll::new().unwrap();
    let taken = |state: &mut State, output| {
        let taken = state.in_view(output, |state| state.gpu_taken(&poll));
        assert!(
            !state.in_view(output, |state| state.dirty.is_empty()),
            "damage waits too"
        );
        taken
    };

    for (busy, waiting) in [(1, 2), (2, 1), (1, 2)] {
        assert!(!taken(state, waiting));

        // The software renderer is done before it returns; an event stands in for a GPU.
        let done = EventFd::new(0, false).unwrap();
        state
            .draw_view(busy, |state| {
                state.gpu_compose_dumb(false).unwrap();
                let fence = done.try_clone().unwrap().into_fd();
                state.render.gpu.as_mut().unwrap().core.hold(fence, &poll)
            })
            .unwrap()
            .unwrap();
        state.in_view(busy, |state| state.dirty.add(Rect::new(0, 0, 200, 48)));
        assert!(taken(state, waiting));
        assert!(taken(state, waiting), "asking again changes nothing");

        done.signal(1).unwrap();
        assert_eq!(poll.wait().unwrap(), wm_render::gpu_capture::CAPTURE);
        state.gpu_capture_wake(&poll, State::gpu_lost);
        assert!(!taken(state, waiting));
        assert!(state.render.gpu.is_some(), "waiting is no lost device");
    }
}

#[stilra_unit::test]
fn gpu_capture_delivers_with_queued_damage_and_waits_after_exclusion_change() {
    use wm_capture::content::Content;
    use wm_capture::frame::Frame;
    use wm_capture::frame::FrameData;

    use std::os::unix::net::UnixStream;
    use std::sync::Arc;
    use wayland_protocols::ext::image_copy_capture::v1::server::ext_image_copy_capture_frame_v1::ExtImageCopyCaptureFrameV1;
    use wayland_server::protocol::wl_buffer::WlBuffer;
    use wm_buffer::shm::Buffer;

    let (harness, _peer) = wm::testing::PassHarness::new(false);
    let (display, mut state) = harness.into_parts();
    let Ok(renderer) = wm_gpu::options::Selection::Vulkan.open("headless", (state.w, state.h))
    else {
        return eprintln!("skipped: no Vulkan device");
    };

    state.render.gpu = Some(wm_state::GpuRenderer::new(renderer));

    let mut handle = display.handle();
    let (server, _client_peer) = UnixStream::pair().unwrap();
    let client = handle
        .insert_client(server, Arc::new(wm_window::spawn::PortalPeer))
        .unwrap();
    let buffer = client
        .create_resource::<WlBuffer, _, State>(
            &handle,
            1,
            Buffer::test_shm(&client, state.w, state.h),
        )
        .unwrap();
    let id = state.capture.allocate_id();
    state.start_capture(id, None, Content::Output { cursor: false }, None);

    let arm = |state: &mut State| {
        let object = client
            .create_resource::<ExtImageCopyCaptureFrameV1, _, State>(
                &handle,
                1,
                wm_capture_proto::Data(FrameData::new(id)),
            )
            .unwrap();
        let mut frame = Frame::new(
            wm::testing::internals::capture::ext_frame(object),
            state.bounds(),
        );
        frame.buffer = Some(buffer.clone());
        frame.captured = true;
        state.capture.sessions[0].frame = Some(frame);
    };
    let wait_copy = |state: &mut State| {
        for _ in 0..200 {
            state.capture_fence_ready();
            let session = &state.capture.sessions[0];
            if session.frame.is_none() && session.copying.is_none() {
                return;
            }

            if let Some(token) = state.sync.poll.wait_timeout(10).unwrap() {
                assert_ne!(
                    token,
                    wm_render::gpu_capture::CAPTURE,
                    "stale GPU capture fence left watched"
                );
            }
        }

        panic!("capture copy never completed");
    };

    // Frame 1 composes and finishes GPU readback; immediate next-frame damage
    // (simulating early-frame-callbacks) must not starve delivery.
    arm(&mut state);
    state.gpu_compose_dumb(false).unwrap();
    let poll = state.sync.poll.clone();
    state.gpu_capture_wake(&poll, State::gpu_lost);
    assert!(state.render.gpu.is_some(), "capture wake kept the renderer");
    state.dirty.add(Rect::new(0, 0, 8, 8));
    assert!(state.has_fresh_gpu_capture());
    assert!(state.stale_areas().is_empty());
    state.flush_capture();
    wait_copy(&mut state);
    assert_eq!(state.capture.sessions[0].seq, 1);

    // An exclusion layout change invalidates the capture epoch: the next frame
    // must wait until recomposed with the updated exclusion layout.
    arm(&mut state);
    state.overlays.banner = Some(wm_view_model::overlay::Banner::message(
        state.w,
        state.h,
        "notice",
        &state.style.theme,
    ));
    state.prepare_capture();
    assert!(!state.has_fresh_gpu_capture());
    assert!(!state.stale_areas().is_empty());
    state.flush_capture();
    assert!(
        state.capture.sessions[0].copying.is_none() && state.capture.sessions[0].frame.is_some(),
        "capture must wait after exclusion change"
    );
    assert_eq!(state.capture.sessions[0].seq, 1);

    // Recompose with the new exclusion layout: delivery succeeds even if
    // next-frame damage is queued immediately after readback finishes.
    state.gpu_compose_dumb(false).unwrap();
    let poll = state.sync.poll.clone();
    state.gpu_capture_wake(&poll, State::gpu_lost);
    assert!(state.render.gpu.is_some(), "capture wake kept the renderer");
    state.dirty.add(Rect::new(0, 0, 8, 8));
    assert!(state.has_fresh_gpu_capture());
    state.flush_capture();
    wait_copy(&mut state);
    assert_eq!(state.capture.sessions[0].seq, 2);
}

#[stilra_unit::test]
fn uninitialized_secondary_view_stays_stale_when_home_gpu_capture_is_fresh() {
    use wm_capture::content::Content;

    let mut scene = Scene::new(0);
    let state = &mut scene.state;
    add_outputs(state, 1);
    state.outputs[1].set_native_size((64, 48));
    display_replaced(state, 1, (64, 48), 60_000);
    assert_eq!(state.outputs[0].canvas, Rect::new(0, 0, 64, 48));
    assert_eq!(state.outputs[1].canvas, Rect::new(64, 0, 64, 48));
    let Ok(renderer) = wm_gpu::options::Selection::Vulkan.open("headless", (64, 48)) else {
        return eprintln!("skipped: no Vulkan device");
    };

    state.render.gpu = Some(wm_state::GpuRenderer::new(renderer));
    state.split_views(&[1, 2]);

    let id = state.capture.allocate_id();
    state.start_capture(id, None, Content::Output { cursor: false }, None);

    // Draw only monitor 1 (home) and complete its GPU capture readback, then queue
    // next-frame damage on monitor 1 while monitor 2 still has parts.gpu == None.
    state
        .draw_view(1, |state| {
            state.gpu_compose_dumb(false).unwrap();
        })
        .unwrap();
    let poll = state.sync.poll.clone();
    state.gpu_capture_wake(&poll, State::gpu_lost);
    assert!(state.render.gpu.is_some());
    state.in_view(1, |state| state.dirty.add(Rect::new(0, 0, 8, 8)));

    let monitor1 = state.outputs[0].canvas;
    let monitor2 = state.outputs[1].canvas;

    assert!(state.in_view(1, |state| state.views.entered_has_gpu()));
    assert!(state.in_view(1, |state| state.gpu_capture_fresh()));
    assert!(!state.in_view(2, |state| state.views.entered_has_gpu()));
    assert!(!state.in_view(2, |state| state.gpu_capture_fresh()));
    assert!(state.has_fresh_gpu_capture());
    assert_eq!(
        state.stale_areas(),
        vec![monitor2],
        "uninitialized monitor 2 must stay stale while fresh monitor 1 is omitted"
    );

    // Once monitor 2 initializes and finishes a GPU capture, neither monitor is stale.
    state
        .draw_view(2, |state| {
            state.gpu_compose_dumb(false).unwrap();
        })
        .unwrap();
    let poll = state.sync.poll.clone();
    state.gpu_capture_wake(&poll, State::gpu_lost);
    assert!(state.render.gpu.is_some());
    assert!(state.in_view(2, |state| state.views.entered_has_gpu()));
    assert!(state.in_view(2, |state| state.gpu_capture_fresh()));
    assert!(state.stale_areas().is_empty());

    // After epoch invalidation, drawing only monitor 2 makes has_fresh_gpu_capture()
    // true via in-place stored view inspection while monitor 1 stays stale.
    state.capture.invalidate_frame();
    state.in_view(1, |state| state.dirty.add(Rect::new(0, 0, 8, 8)));
    state.in_view(2, |state| state.dirty.add(monitor2));
    assert!(!state.has_fresh_gpu_capture());
    state
        .draw_view(2, |state| {
            state.gpu_compose_dumb(false).unwrap();
        })
        .unwrap();
    let poll = state.sync.poll.clone();
    state.gpu_capture_wake(&poll, State::gpu_lost);
    assert!(state.render.gpu.is_some());
    assert!(state.has_fresh_gpu_capture());
    assert_eq!(state.stale_areas(), vec![monitor1]);
}
