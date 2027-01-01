use super::*;
use crate::render::gpu::hdr::NativeUpload as _;
use crate::render::gpu::retention::RetentionFrame as _;
use crate::render::overview::input::OverviewInputState as _;
use crate::window_management::overview::OverviewControlState as _;

#[stilra_unit::test]
fn off_workspace_hdr_native_texture_is_evicted_unless_shown() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let settings = crate::render::output_color::Settings {
        white: Some(203),
        frame_average: None,
        peak: Some(1000.),
        min: None,
        edid_primaries: None,
        tuning: Default::default(),
        monitor: Default::default(),
    };
    crate::render::output_color::start_with_target(
        &mut state,
        settings,
        wm_core::pixels::Pixels::Pending,
    );
    let pq = stilra_color::ColorDescription {
        transfer: stilra_color::Transfer::Pq,
        ..Default::default()
    };
    let id = state.surfaces[1].id;
    {
        let surface = &mut state.surfaces[1];
        surface.mapped = true;
        surface.rect = Some(Rect::new(0, 0, 8, 4));
        surface.image.w = 8;
        surface.image.h = 4;
        surface.image.pixels = crate::state::PixelStorage::new(8 * 4 * 4);
        surface.hints.color = Some(Box::new(
            crate::commit::color::SurfaceColor::described_for_test(pq),
        ));
    }
    crate::render::hdr_surface::import(&mut state, 1);
    crate::render::hdr_surface::plan(&mut state, None);

    let native = super::super::hdr::native_texture(id);
    assert!(super::super::hdr::native_shown(&state, native));

    // Off-workspace surface (no rect, no visual, no overview, not captured) evicts native.
    state.surfaces[1].rect = None;
    state.surfaces[1].visual = None;
    state.surfaces[1].captured = false;
    assert!(!super::super::hdr::native_shown(&state, native));

    // Capture or overview keeps native resident.
    state.surfaces[1].captured = true;
    assert!(super::super::hdr::native_shown(&state, native));
    state.surfaces[1].captured = false;

    state.model.insert_with_geometry(id, None, None);
    state.cycle_overview();
    assert!(super::super::hdr::native_shown(&state, native));
    state.finish_overview(false);
    state.advance_overview(stilra_sys::time::monotonic_ns() + 10_000_000_000);
    assert!(!state.render.anim.overview.visible());
    assert!(!super::super::hdr::native_shown(&state, native));

    // End-to-end eviction + reveal re-upload on a Vulkan Canvas.
    let Ok(device) = stilra_sys_vulkan::vk::Device::open(0) else {
        return;
    };

    let graphics = std::rc::Rc::new(
        stilra_sys_vulkan::vk::QuadPipelines::new(std::rc::Rc::new(device)).unwrap(),
    );
    let mut canvas = stilra_sys_vulkan::vk::Canvas::new(graphics, 8, 4).unwrap();
    let mut native_images = super::super::hdr::NativeImages::default();
    let mut merged = Vec::new();
    let mut retention = super::super::retention::Retention::default();
    let holds = super::super::shm_holds::Holds::default();

    // Visible: uploads native_texture.
    state.surfaces[1].rect = Some(Rect::new(0, 0, 8, 4));
    {
        let mut uploads = canvas.uploads().unwrap();
        native_images
            .upload(&mut uploads, &state.surfaces[1], None, &mut merged)
            .unwrap();
        drop(uploads.paint().unwrap().submit().unwrap());
    }

    canvas.reap_completed().unwrap();
    assert!(canvas.has_texture(native));

    // Hidden off-workspace: retain evicts native_texture.
    state.surfaces[1].rect = None;
    retention.prepare(&state, &canvas, &holds);
    {
        let mut uploads = canvas.uploads().unwrap();
        uploads.retain(retention.for_frame(&state));
        drop(uploads.paint().unwrap().submit().unwrap());
    }

    canvas.reap_completed().unwrap();
    assert!(!canvas.has_texture(native));

    // Revealed again: NativeImages::upload sees fresh=true and re-uploads cleanly.
    state.surfaces[1].rect = Some(Rect::new(0, 0, 8, 4));
    {
        let mut uploads = canvas.uploads().unwrap();
        native_images
            .upload(&mut uploads, &state.surfaces[1], None, &mut merged)
            .unwrap();
        drop(uploads.paint().unwrap().submit().unwrap());
    }

    canvas.reap_completed().unwrap();
    assert!(canvas.has_texture(native));
}
