use std::rc::Rc;
use stilra_sys_vulkan::vk::{Area, Canvas, Device, QuadPipelines};
use wm::testing::internals::backend::kms::dispatch::drm::complete_kms_staging;
use wm_gpu::staging::STAGING_IDLE;
use wm_gpu_frame::frame_loop::GpuLostState;
use wm_gpu_frame::lost::GpuLostPeerState as _;
use wm_render::gpu_capture::{CAPTURE, CaptureStateOps};
use wm_state::State;

#[stilra_unit::test]
fn kms_flip_completion_arms_staging_idle_and_reclaims_oversized_upload() {
    let Ok(device) = Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let canvas = Canvas::new(graphics, 64, 64).unwrap();
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    state.render.gpu = Some(wm_state::GpuRenderer::new(wm_gpu::Renderer::new(canvas)));
    state.dirty.clear();

    // Record a >512 KiB upload and hold the render fence just as kms_compose does.
    let pixels = vec![0x7fu8; 512 * 512 * 4];
    let fence = {
        let gpu = state.render.gpu.as_mut().unwrap();
        let mut uploads = gpu.core.canvas.uploads().unwrap();
        uploads.texture(1, 512, 512, true).unwrap();
        uploads
            .write(
                1,
                Area {
                    x: 0,
                    y: 0,
                    width: 512,
                    height: 512,
                },
                &pixels,
                &[],
            )
            .unwrap();
        let fence = uploads.paint().unwrap().submit().unwrap();
        gpu.core.canvas.completed().unwrap();
        gpu.core.staging.submitted();
        fence
    };
    let poll = state.sync.poll.clone();
    state
        .render
        .gpu
        .as_mut()
        .unwrap()
        .core
        .capture
        .hold(fence, &poll)
        .unwrap();

    assert!(
        state
            .render
            .gpu
            .as_ref()
            .unwrap()
            .core
            .canvas
            .memory()
            .upload_ring
            > 512 * 1024
    );

    // Complete fence handling just as flip_completed + event loop do: hardware sync_files
    // carry a kernel timestamp immediately, while software Vulkan's EventFd fallback arms CAPTURE.
    if state.gpu_signalled(&poll, State::gpu_lost).is_none() {
        assert_eq!(poll.wait_timeout(50).unwrap(), Some(CAPTURE));
        state.gpu_wake(CAPTURE, &poll, 60_000).unwrap();
    }
    let gpu = state.render.gpu.as_ref().unwrap();
    assert!(!gpu.core.capture.holds_fence());
    assert!(gpu.core.canvas.has_transient_uploads());

    // While a follow-up frame is pending, STAGING_IDLE must not arm yet.
    complete_kms_staging(&mut state, true);
    assert_eq!(poll.try_wait().unwrap(), None);

    // Once idle (no follow-up frame), KMS flip completion arms STAGING_IDLE.
    complete_kms_staging(&mut state, false);
    assert_eq!(poll.wait_timeout(500).unwrap(), Some(STAGING_IDLE));

    // Serving STAGING_IDLE runs trim_idle_uploads and reclaims oversized staging.
    state.gpu_wake(STAGING_IDLE, &poll, 60_000).unwrap();
    let gpu = state.render.gpu.as_ref().unwrap();
    assert!(!gpu.core.canvas.has_transient_uploads());
    assert_eq!(gpu.core.canvas.memory().upload_ring, 512 * 1024);
}

#[stilra_unit::test]
fn rel_accumulator_combines_xy_and_classifies_routed_pointer_events() {
    use stilra_sys_display::evdev::InputEvent;
    use wm::testing::internals::backend::kms::seat::read::RelAccumulator;
    use wm::testing::internals::backend::kms::seat::read::is_routed_pointer_event;

    let mut acc = RelAccumulator::default();
    assert!(acc.take().is_none());

    acc.add_x(3.0, Some(100));
    acc.add_y(-5.0, Some(101));
    acc.add_x(2.0, None);
    assert_eq!(acc.take(), Some(((5.0, -5.0), Some(101))));
    assert!(acc.take().is_none());

    let rel_x = InputEvent {
        kind: 2,
        code: 0,
        value: 4,
        ..Default::default()
    };
    let syn = InputEvent {
        kind: 0,
        code: 0,
        value: 0,
        ..Default::default()
    };
    let btn_left = InputEvent {
        kind: 1,
        code: 272,
        value: 1,
        ..Default::default()
    };
    let key_a = InputEvent {
        kind: 1,
        code: 30,
        value: 1,
        ..Default::default()
    };
    assert!(is_routed_pointer_event(&rel_x));
    assert!(is_routed_pointer_event(&syn));
    assert!(is_routed_pointer_event(&btn_left));
    assert!(!is_routed_pointer_event(&key_a));
}

#[stilra_unit::test]
fn callback_vblank_completion_records_wakeup_work() {
    use std::{env, process::Command};
    use stilra_sys::event::{
        Poll, Timer, handler_done, handler_start, set_wakeup_counting, wakeup_sources,
    };
    use stilra_sys_display::drm::FlipEvent;
    use wm::testing::internals::backend::kms::dispatch::drm::complete_vblank_callback;
    use wm_backend_kms::timing::Timing;
    use wm_backend_kms::vblank::Vblank;

    const TOKEN: u64 = 0x7e57_d2a1;

    if env::var_os("ISOLATED_DRM_VBLANK_WORK").is_none() {
        let status = Command::new(env::current_exe().unwrap())
            .env("ISOLATED_DRM_VBLANK_WORK", "1")
            .arg("callback_vblank_completion_records_wakeup_work")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }

    let (mut display, mut state, mut client) = crate::backend::kms::tests::timing::cursor_state();
    let mut vblank = Vblank::default();
    let mut timing = Timing::new(60_000);
    let cookie = vblank.request(|_| Ok(())).unwrap().unwrap();
    vblank.track(cookie, &mut state, None);

    let event = |user_data| FlipEvent {
        sequence: 1,
        seconds: 1,
        microseconds: 0,
        crtc: 7,
        user_data,
        page_flip: false,
    };

    let poll = Poll::new().unwrap();
    let mut timer = Timer::registered(&poll, TOKEN).unwrap();
    set_wakeup_counting(true);

    timer.set_at(1).unwrap();
    assert_eq!(poll.wait_timeout(100).unwrap(), Some(TOKEN));
    let _ = timer.consume();

    // A stale/non-matching event completes nothing and must remain `no_work`.
    let stale_stamp = handler_start();
    assert!(!complete_vblank_callback(
        &mut vblank,
        &mut timing,
        &event(cookie.wrapping_sub(1)),
        &mut state,
    ));
    handler_done(TOKEN, stale_stamp);

    // A matching callback-only vblank event delivers frame callbacks and records work.
    let vblank_stamp = handler_start();
    assert!(complete_vblank_callback(
        &mut vblank,
        &mut timing,
        &event(cookie),
        &mut state,
    ));
    handler_done(TOKEN, vblank_stamp);

    set_wakeup_counting(false);

    let source = wakeup_sources()
        .into_iter()
        .find(|source| source.token == Some(TOKEN))
        .expect("recorded test wakeup token");
    assert_eq!(source.cpu.dispatches, 2);
    assert_eq!(source.cpu.no_work, 1);
    client.assert_done(&mut display, &[0]);
}

#[stilra_unit::test]
fn is_evdev_token_excludes_kms_control_and_secondary_repaint_tokens() {
    use wm::testing::internals::backend::kms::is_evdev_token;

    assert!(!is_evdev_token(0));
    assert!(!is_evdev_token((1 << 54) - 1));
    assert!(is_evdev_token(1 << 54));
    assert!(is_evdev_token((1 << 54) + 7));
    assert!(is_evdev_token((1 << 55) - 1));
    assert!(!is_evdev_token(1 << 55));
    assert!(!is_evdev_token((1 << 55) + 5));
    assert!(!is_evdev_token((1 << 55) + 7));
    assert!(!is_evdev_token((1 << 55) + 64));
}
