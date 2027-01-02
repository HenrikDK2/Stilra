use std::os::unix::fs::FileExt;
use stilra_color::{ColorDescription, Transfer};
use wayland_server::Resource;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wm::testing::internals::output::output_size::display_replaced;
use wm_buffer::shm::Buffer;
use wm_buffer::staged::Update;
use wm_compose::plane_scene::PlanesSceneState as _;
use wm_core::layout::Rect;
use wm_gpu_frame::direct::*;
use wm_gpu_frame::frame_loop::GpuModState as _;
use wm_gpu_frame::scanout::KmsScanoutState;
use wm_gpu_frame::scanout::refusal::ScanoutRefusalState as _;
use wm_state::State;

pub(crate) mod async_flip;
pub(crate) mod pq_scanout;

#[stilra_unit::test]
fn entering_headless_direct_presentation_leaves_no_repaint_pending() {
    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let size = (64, 32);
    display_replaced(&mut state, 1, size, 60_000);
    let Some(renderer) =
        wm_testbed::vulkan::renderer_with_selection(wm_gpu::options::Selection::Software, size)
    else {
        return;
    };

    state.render.gpu = Some(renderer);

    let bounds = state.bounds();
    let surface = &mut state.surfaces[1];
    let client = surface.obj.client().unwrap();
    let buffer = client
        .create_resource::<WlBuffer, _, State>(
            &display.handle(),
            1,
            Buffer::test_shm(&client, size.0, size.1),
        )
        .unwrap();
    surface.held = DirectPresent::from_resource(&buffer);
    surface.mapped = true;
    surface.rect = Some(bounds);
    surface.image.w = size.0;
    surface.image.h = size.1;
    surface.image.alpha = false;
    surface.decoration.border = false;

    state.dirty.add(Rect::new(0, 0, 1, 1));
    let poll = state.sync.poll.clone();
    state.headless_compose(&poll).unwrap();
    assert!(state.direct.presented.is_some());
    assert!(state.render.gpu.as_ref().unwrap().core.direct);
    assert!(
        state.dirty.is_empty(),
        "a completed direct frame needs no redraw"
    );

    let shown = state.clock.seq;
    state.headless_compose(&poll).unwrap();
    assert_eq!(state.clock.seq, shown);
}

#[stilra_unit::test]
fn leaving_direct_present_preserves_damage_for_the_next_commit() {
    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let client = state.surfaces[1].obj.client().unwrap();
    let buffer = || {
        client
            .create_resource::<WlBuffer, _, State>(
                &display.handle(),
                1,
                Buffer::test_shm(&client, 8, 4),
            )
            .unwrap()
    };
    let current = buffer();
    let next = buffer();
    let pixels = [17u8, 43, 109, 255].repeat(32);
    current
        .data::<Buffer>()
        .unwrap()
        .file
        .write_all_at(&pixels, 0)
        .unwrap();

    for damage in [None, Some(Rect::new(1, 1, 4, 2))] {
        let surface = &mut state.surfaces[1];
        surface.image.w = 8;
        surface.image.h = 4;
        surface.held = DirectPresent::from_resource(&current);
        surface.staged.buffer = Update::Set(next.clone());
        surface.damage.clear();
        if let Some(rect) = damage {
            surface.damage.add(rect);
        }
        state.direct.path = Some(PresentPath::Direct);
        state.prepare_present();

        let surface = &state.surfaces[1];
        assert!(surface.held.is_none());
        assert_eq!(&surface.image.pixels[..], &pixels);
        assert_eq!(surface.staged.buffer.as_set(), Some(&next));
        assert_eq!(
            surface.damage.iter().collect::<Vec<_>>(),
            damage.into_iter().collect::<Vec<_>>()
        );
    }
}

#[stilra_unit::test]
fn pq_content_the_output_would_not_change_reaches_the_display_as_it_is() {
    use wm_core::pixels::Pixels;
    use wm_view_model::hdr_white::Settings;

    use stilra_color::{Luminance, MasteringDisplay, Primaries};

    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let settings = Settings {
        white: None,
        frame_average: None,
        peak: Some(1000.),
        min: None,
        edid_primaries: None,
        tuning: Default::default(),
        monitor: Default::default(),
    };

    let pq = |max: f32| ColorDescription {
        primaries: Primaries::Bt2020,
        transfer: Transfer::Pq,
        luminance: Luminance {
            reference_white: 203.,
            min: 0.,
            max,
            max_cll: None,
            max_fall: None,
        },
        mastering: Some(MasteringDisplay {
            primaries: Primaries::Bt2020,
            min: 0.,
            max,
        }),
    };
    let reaches = |state: &mut State, color: ColorDescription| {
        state.surfaces[1].hints.color = Some(Box::new(
            wm_commit::color::SurfaceColor::described_for_test(color),
        ));
        state.color_reaches_output(&state.surfaces[1])
    };

    // SDR output: only the default description is shown as it is.
    assert!(reaches(&mut state, ColorDescription::default()));
    assert!(!reaches(&mut state, pq(1000.)));

    wm_color_ops::output_color::start_with_target(&mut state, settings.clone(), Pixels::Pending);
    let output = state.render.output_color.as_ref().unwrap().description;
    assert!(
        !reaches(&mut state, output),
        "matching tags still allow above-peak codes"
    );
    assert!(
        !reaches(&mut state, pq(600.)),
        "mastering metadata cannot bound the actual pixels"
    );
    assert!(!reaches(&mut state, pq(1000.)));
    assert!(
        !reaches(&mut state, pq(4000.)),
        "brighter content is tone mapped"
    );
    let bright = ColorDescription {
        mastering: None,
        ..pq(4000.)
    };
    assert!(
        !reaches(&mut state, bright),
        "a declared PQ peak also needs tone mapping"
    );
    assert!(!reaches(
        &mut state,
        ColorDescription {
            mastering: None,
            ..pq(10_000.)
        }
    ));

    let settings = Settings {
        peak: Some(10_000.),
        ..settings
    };
    wm_color_ops::output_color::start_with_target(&mut state, settings, Pixels::Pending);
    let output = state.render.output_color.as_ref().unwrap().description;
    assert!(reaches(&mut state, output));
    assert!(reaches(&mut state, pq(600.)));
    assert!(
        !reaches(&mut state, ColorDescription::default()),
        "SDR is converted"
    );
    let mut p3 = pq(1000.);
    p3.primaries = Primaries::DisplayP3;
    assert!(!reaches(&mut state, p3), "other primaries are converted");
}

#[stilra_unit::test]
fn only_opaque_fullscreen_output_codes_skip_night_light() {
    use wm_core::pixels::Pixels;
    use wm_view_model::hdr_white::Settings;

    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let settings = Settings {
        white: None,
        frame_average: None,
        peak: Some(10_000.),
        min: None,
        edid_primaries: None,
        tuning: Default::default(),
        monitor: Default::default(),
    };
    wm_color_ops::output_color::start_with_target(&mut state, settings, Pixels::Pending);
    let output = state.render.output_color.as_ref().unwrap().description;
    let reaches = |state: &State| state.color_reaches_output(&state.surfaces[1]);

    let bounds = state.bounds();
    let surface = &mut state.surfaces[1];
    surface.hints.color = Some(Box::new(
        wm_commit::color::SurfaceColor::described_for_test(output),
    ));
    let id = surface.id;
    surface.rect = Some(bounds);
    surface.image.w = bounds.w;
    surface.image.h = bounds.h;
    surface.image.ten_bit = true;
    surface.image.alpha = false;
    state.model.insert_with_geometry(id, None, None);

    wm_color_ops::output_color::set_temperature(&mut state, Some(4200.));
    assert!(!reaches(&state), "window needs night light");
    state.model.set_fullscreen(id, true);
    assert!(reaches(&state), "opaque fullscreen copy");

    state.surfaces[1].image.alpha = true;
    assert!(!reaches(&state), "translucent light blend");
    state.surfaces[1].image.alpha = false;
    state.surfaces[1].image.ten_bit = false;
    assert!(!reaches(&state), "no eight-bit copy");
    state.model.set_fullscreen(id, false);
    state.surfaces[1].image.ten_bit = true;
    wm_color_ops::output_color::set_temperature(&mut state, None);
    assert!(reaches(&state), "neutral window");
}

#[stilra_unit::test]
fn refused_unreadable_primary_releases_the_lease_into_the_composed_fallback() {
    use wm_buffer::dmabuf::Image;
    use wm_gpu_frame::scanout::FakeDevice;
    use wm_gpu_frame::scanout::Scanout;
    use wm_kms::planes::PlaneModel;
    use wm_kms::planes::Planner;

    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    display_replaced(&mut state, 1, (8, 4), 60_000);
    let bounds = state.bounds();
    let model: PlaneModel = "default".parse().unwrap();
    state.direct.scanout = Some(Scanout::fake("default".parse().unwrap(), &model));
    state.direct.planes = Some(Planner::new(model));
    state.direct.cpu_dmabuf = true;

    let surface = &mut state.surfaces[1];
    let client = surface.obj.client().unwrap();
    let buffer = client
        .create_resource::<WlBuffer, _, State>(&display.handle(), 1, Image::unmapped_for_test())
        .unwrap();
    surface.rect = Some(bounds);
    surface.mapped = true;
    surface.image.w = 8;
    surface.image.h = 4;
    surface.dma.current = Some(buffer.clone());
    surface.held = DirectPresent::from_dmabuf(&buffer);
    state.dirty.add(bounds);
    state.prepare_present();
    assert!(state.direct.presented.is_some());

    let mut refusing: FakeDevice = "noimport=XR24".parse().unwrap();
    assert!(state.scan_out(&mut refusing, None).is_none());
    state.repair_scanout_leases(false);
    assert!(state.direct.presented.is_none());
    let surface = &state.surfaces[1];
    assert!(surface.held.is_none());
    assert_eq!(surface.dma.current.as_ref(), Some(&buffer));
    assert_eq!(surface.image.pixels.len(), 8 * 4 * 4);
    assert!(!state.dirty.is_empty());
}
