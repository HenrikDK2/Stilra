use super::complete_kms_staging;
use crate::render::gpu::{CAPTURE, STAGING_IDLE};
use std::rc::Rc;
use stilra_sys_vulkan::vk::{Area, Canvas, Device, QuadPipelines};

#[stilra_unit::test]
fn kms_flip_completion_arms_staging_idle_and_reclaims_oversized_upload() {
    let Ok(device) = Device::open(0) else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
    let canvas = Canvas::new(graphics, 64, 64).unwrap();
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    state.render.gpu = Some(crate::gpu::Renderer::new(wm_gpu::Renderer::new(canvas)));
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
        let fence = uploads.paint().submit().unwrap();
        gpu.core.canvas.completed().unwrap();
        gpu.core.staging.submitted();
        fence
    };
    let poll = state.dma_poll.clone();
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
    if state.gpu_signalled(&poll).is_none() {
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
