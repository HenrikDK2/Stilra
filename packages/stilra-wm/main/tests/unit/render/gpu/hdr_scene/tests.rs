//! Deterministic unit tests for unified 10-bpc Gamma 2.2 HDR compositing:
//! color math parity, SDR capture round-trip, Seek-over-T3-Code, Print-Screen-over-HDR,
//! Direct-to-PQ fast path preservation, and SDR/mixed-HDR isolation.
pub(crate) mod capture;

use std::sync::Arc;
use stilra_color::{ColorDescription, Primaries, Transfer, pq_encode};
use stilra_protocols::server::share::wm_share_session_v1::WmShareSessionV1;
use stilra_sys_vulkan::vk::CapturePlanes;
use wayland_server::{
    Display, Resource,
    backend::{ClientId, Handle, ObjectData, ObjectId, protocol::Message},
};
use wm::testing::internals::output::output_size::display_replaced;
use wm_capture::ring::Ring;
use wm_capture_model::source::ShareSource;
use wm_capture_model::stream::{Stream, XRGB8888};
use wm_color_ops::hdr_switch::reapply_hdr;
use wm_color_ops::output_color;
use wm_color_ops::output_color::{Settings, start_with_target};
use wm_commit::color::SurfaceColor;
use wm_commit_model::hdr_image::Path;
use wm_core::pixels::PixelStorage;
use wm_core::{
    config::{ColorTuning, HdrMode},
    layout::Rect,
    pixels::Pixels,
};
use wm_gpu_scene::hdr_scene::{SceneColor, *};
use wm_render::gpu_capture::CaptureStateOps as _;
use wm_render::views::frame::ViewsFrameState as _;
use wm_state::State;
use wm_window::outputs::add_outputs;

struct DummySession;

impl ObjectData<State> for DummySession {
    fn request(
        self: Arc<Self>,
        _: &Handle,
        _: &mut State,
        _: ClientId,
        _: Message<ObjectId, std::os::fd::OwnedFd>,
    ) -> Option<Arc<dyn ObjectData<State>>> {
        None
    }

    fn destroyed(self: Arc<Self>, _: &Handle, _: &mut State, _: ClientId, _: ObjectId) {}
}

fn hdr_settings(white: u16, peak: f64, vividness: u8) -> Settings {
    Settings {
        white: Some(white),
        frame_average: None,
        peak: Some(peak),
        min: None,
        edid_primaries: None,
        tuning: ColorTuning {
            vividness,
            ..Default::default()
        },
        monitor: Default::default(),
    }
}

fn hdr_state(settings: Settings) -> (Display<State>, State, Box<dyn std::any::Any>) {
    let (display, mut state, client) = crate::backend::kms::tests::timing::cursor_state();
    start_with_target(&mut state, settings, Pixels::Pending);
    (display, state, Box::new(client))
}

fn setup_hdr_window(state: &mut State, index: usize, rect: Rect, alpha: bool, gpu_backed: bool) {
    let pq = ColorDescription {
        primaries: Primaries::Bt2020,
        transfer: Transfer::Pq,
        ..Default::default()
    };
    let surface = &mut state.surfaces[index];
    surface.mapped = true;
    surface.rect = Some(rect);
    surface.decoration.border = false;
    surface.image.w = rect.w;
    surface.image.h = rect.h;
    surface.image.alpha = alpha;
    surface.image.ten_bit = false;

    let mut pixels = PixelStorage::new((rect.w * rect.h * 4) as usize);
    pixels.as_chunks_mut::<4>().0.fill([0x88, 0x88, 0x88, 0xff]);
    surface.image.pixels = pixels;
    surface.image.solid_rows = vec![None; rect.h as usize];
    surface.hints.color = Some(Box::new(SurfaceColor::described_for_test(pq)));
    surface.damage.add(Rect::new(0, 0, rect.w, rect.h));

    if gpu_backed {
        wm_commit_pixels::hdr_import::sampled_with(state, index, true);
    } else {
        wm_commit_pixels::hdr_import::import(state, index);
    }

    state.dirty.add(rect);
}

fn attach_output_sdr_capture(display: &Display<State>, state: &mut State) {
    let client = state.surfaces[1].obj.client().unwrap();
    let object = client
        .create_resource_from_objdata::<WmShareSessionV1, State>(
            &display.handle(),
            2,
            Arc::new(DummySession),
        )
        .unwrap();
    let source = ShareSource::Output {
        output: "WM-1".into(),
    };
    let area = state.bounds();
    let size = (area.w, area.h);
    let mut stream = Stream::new(2, object, client.id(), source, area, true, size, size);
    stream.ring = Some(Ring::allocate(1, 16, 16, false, XRGB8888).unwrap());
    state.capture.streams.push(stream);
}

#[stilra_unit::test]
fn hdr_scene_params_matches_frame_transform_across_tuning_and_white_above_peak() {
    let cases = [
        ("srgb-default", hdr_settings(203, 1000., 0), None),
        ("vivid-50", hdr_settings(250, 1000., 50), None),
        ("warm-3500k", hdr_settings(300, 1000., 25), Some(3500.)),
        ("white-above-peak", hdr_settings(1200, 1000., 0), None),
    ];
    let samples = [
        [0.0, 0.0, 0.0],
        [0.25, 0.25, 0.25],
        [0.5, 0.5, 0.5],
        [1.0, 1.0, 1.0],
        [1.0, 0.0, 0.0],
        [0.2, 0.8, 0.4],
    ];

    for (name, settings, temp) in cases {
        let (_display, mut state, _client) = hdr_state(settings);
        if let Some(kelvin) = temp {
            output_color::set_temperature(&mut state, Some(kelvin));
        }

        let output = state.render.output_color.as_ref().unwrap();
        let params = output.hdr_scene_params();
        let frame = output.frame_transform();

        if name == "white-above-peak" {
            assert!(params.peak_comp >= 1200.0);
            assert!((params.sdr_white_g22 - 1.0).abs() < 1e-6);
        }

        for rgb in samples {
            let h = params.sdr_rgba_to_hdr([rgb[0], rgb[1], rgb[2], 1.0]);
            let pq_from_hdr = [0, 1, 2].map(|c| pq_encode(params.peak_comp * h[c].powf(2.2)));
            let pq_from_frame = frame.pixel(rgb);
            for c in 0..3 {
                assert!(
                    (pq_from_hdr[c] - pq_from_frame[c]).abs() < 1e-3,
                    "{name} rgb={rgb:?} ch={c}: unified={} vs frame={}",
                    pq_from_hdr[c],
                    pq_from_frame[c]
                );
            }
        }
    }
}

#[stilra_unit::test]
fn seek_over_t3_code_uses_unified_hdr_scene_and_stays_shadowless() {
    let (_display, mut state, _client) = hdr_state(hdr_settings(604, 1000., 0));
    display_replaced(&mut state, 1, (1920, 1080), 60_000);
    state.render.effects_enabled = true;

    let t3_rect = Rect::new(0, 0, 1920, 1080);
    setup_hdr_window(&mut state, 1, t3_rect, true, true);
    state.surfaces[1].scale = wm_output::scale::Scale::from_120(138); // 1.15x

    // Seek: 560x272 blurred/frosted translucent layer overlay above T3 Code.
    let seek_rect = Rect::new(680, 404, 560, 272);
    let seek = &mut state.surfaces[0];
    seek.mapped = true;
    seek.rect = Some(seek_rect);
    seek.decoration.border = false;
    seek.image.w = seek_rect.w;
    seek.image.h = seek_rect.h;
    seek.image.alpha = true;
    seek.image.pixels = PixelStorage::new((seek_rect.w * seek_rect.h * 4) as usize);
    seek.material.effects.blur = 12;
    seek.material.effects.frost = 8;
    seek.order.layer = 2;
    seek.scale = wm_output::scale::Scale::from_120(138);
    state.dirty.add(t3_rect);

    assert!(use_unified_hdr_scene(&state));
    assert!(params_if_active(&state).is_some());

    wm_hdr::paths::plan_unified(&mut state);

    let hdr = state.surfaces[1].image.hdr.as_ref().unwrap();
    assert_eq!(hdr.output_path(), Some(Path::Over));
    assert!(!hdr.shadow.get());
    assert!(wm_gpu_scene::lazy::shadowless(&state.surfaces[1]));

    if let Some(gpu) = wm_testbed::vulkan::renderer((state.w, state.h)) {
        // Legacy RGBA16F light target is never allocated on unified HDR scene frames.
        assert_eq!(gpu.core.canvas.memory().output_stage, 0);
    }
}

#[stilra_unit::test]
fn print_screen_over_hdr_keeps_native_path_and_supplies_sdr_capture() {
    let (display, mut state, _client) = hdr_state(hdr_settings(604, 1000., 0));
    let rect = Rect::new(0, 0, 16, 16);
    setup_hdr_window(&mut state, 1, rect, false, true);
    attach_output_sdr_capture(&display, &mut state);

    assert!(state.gpu_capture_planes() == CapturePlanes::Scene);
    assert!(use_unified_hdr_scene(&state));
    assert!(params_if_active(&state).is_some());

    wm_hdr::paths::plan_unified(&mut state);

    let hdr = state.surfaces[1].image.hdr.as_ref().unwrap();
    assert_eq!(hdr.output_path(), Some(Path::Direct));
    assert!(!hdr.shadow.get());
    assert!(wm_gpu_scene::lazy::shadowless(&state.surfaces[1]));
    let output = state.render.output_color.as_ref().unwrap();
    let capture_color = output.sdr_capture_color();
    assert_eq!(capture_color.dst[0], 604.0);
    let quad_color = output.hdr_quad_color(hdr.native().2, false, true);
    assert_eq!(quad_color.dst[1], output.hdr_peak_comp());
}

#[stilra_unit::test]
fn single_opaque_sdr_surface_preserves_direct_to_pq_fast_path() {
    let (_display, mut state, _client) = hdr_state(hdr_settings(203, 1000., 0));
    let rect = Rect::new(0, 0, 32, 32);
    let sdr = &mut state.surfaces[0];
    sdr.mapped = true;
    sdr.rect = Some(rect);
    sdr.image.w = rect.w;
    sdr.image.h = rect.h;
    sdr.image.alpha = false;
    sdr.image.pixels = PixelStorage::new((rect.w * rect.h * 4) as usize);

    assert!(state.supports_unified_hdr());
    assert!(!use_unified_hdr_scene(&state));
}

#[stilra_unit::test]
fn sdr_only_and_mixed_hdr_do_not_use_unified_hdr_scene() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    assert!(!state.supports_unified_hdr());
    assert!(!use_unified_hdr_scene(&state));

    add_outputs(&mut state, 1);
    state.outputs[0].canvas = Rect::new(0, 0, 16, 16);
    state.outputs[1].canvas = Rect::new(16, 0, 16, 16);
    state.hdr.per_output = Some(true);
    let left = state.outputs[0].name.clone();
    state.hdr.overrides.push((left, HdrMode::Off));
    reapply_hdr(&mut state, &hdr_settings(203, 1000., 0));

    assert!(state.mixed_hdr());
    assert!(!state.supports_unified_hdr());
    assert!(!use_unified_hdr_scene(&state));
}
