use super::*;
use wm::testing::internals::output::output_size::display_replaced;
use wm_buffer::dmabuf::Image;
use wm_color_ops::output_color::{
    Settings, {self},
};
use wm_core::pixels::Pixels;
use wm_gpu_frame::scanout::{FakeDevice, KmsScanoutState, Scanout, device};
use wm_kms::planes::{PlaneModel, Planner};

#[stilra_unit::test]
fn primary_plane_uses_pq_only_when_the_output_preserves_every_code() {
    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    display_replaced(&mut state, 1, (8, 4), 60_000);
    let bounds = state.bounds();
    let model: PlaneModel = "default".parse().unwrap();
    let planes = device::fake_planes(&model);
    let mut device: FakeDevice = "default".parse().unwrap();
    device.set_planes(&planes);
    state.direct.scanout = Some(Scanout::new(planes, 7, &model));
    state.direct.planes = Some(Planner::new(model));
    state.direct.cpu_dmabuf = true;

    let surface = &mut state.surfaces[1];
    let client = surface.obj.client().unwrap();
    let mut image = Image::unmapped_for_test();
    image.format = *b"XR30";
    let buffer = client
        .create_resource::<WlBuffer, _, State>(&display.handle(), 1, image)
        .unwrap();

    surface.rect = Some(bounds);
    surface.mapped = true;
    surface.decoration.border = false;
    surface.image.w = bounds.w;
    surface.image.h = bounds.h;
    surface.image.alpha = false;
    surface.image.ten_bit = true;

    surface.dma.current = Some(buffer.clone());
    surface.staged.buffer = Update::Set(buffer.clone());
    surface.held = DirectPresent::from_dmabuf(&buffer);
    let id = surface.id;
    state.model.insert_with_geometry(id, None, None);
    state.model.set_fullscreen(id, true);

    for (panel_peak, tagged_peak, direct) in [
        (1000., 4000., false),
        (1000., 10_000., false),
        (1000., 1000., false),
        (10_000., 10_000., true),
    ] {
        let mut settings = Settings::reloaded(&Default::default(), None, None);
        settings.peak = Some(panel_peak);
        output_color::start_with_target(&mut state, settings, Pixels::Pending);
        let mut source = state.render.output_color.as_ref().unwrap().description;
        source.luminance.max = tagged_peak;
        state.surfaces[1].hints.color = Some(Box::new(
            wm_commit::color::SurfaceColor::described_for_test(source),
        ));
        state.plan_planes(State::color_reaches_output);
        assert_eq!(
            state.retain_candidate(1),
            direct,
            "panel {panel_peak}, source {tagged_peak}"
        );
        assert_eq!(
            state.scan_out(&mut device, None).is_some(),
            direct,
            "primary request for panel {panel_peak}, source {tagged_peak}",
        );
    }
}
