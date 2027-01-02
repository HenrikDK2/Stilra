use wm_capture_ops::window::intake::WindowIntake as _;
use wm_capture_proto::share::ShareSessions as _;
use wm_hdr::visibility::HdrState;
pub(crate) mod capture;
pub(crate) mod gpu_damage;
pub(crate) mod half_float;

use super::*;
use std::sync::Arc;
use stilra_color::{ColorDescription, Transfer};
use stilra_protocols::server::share::wm_share_session_v1::WmShareSessionV1;
use wayland_server::{
    Display, Resource,
    backend::{ClientId, Handle, ObjectData, ObjectId, protocol::Message},
};
use wm_capture::ring::Ring;
use wm_capture_model::source::{Resolved, ShareSource};
use wm_capture_model::stream::{Purpose, Stream, XRGB8888};
use wm_color_ops::color_control::set_reference_white;
use wm_color_ops::output_color::{Settings, start_with_target};
use wm_commit::color::SurfaceColor;
use wm_commit_model::hdr_image::Path;
use wm_core::pixels::{PixelStorage, Pixels};
use wm_render::hdr_stream::XR30;
use wm_state::State;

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

fn hdr_state() -> (Display<State>, State, Box<dyn std::any::Any>) {
    let (display, mut state, client) = crate::backend::kms::tests::timing::cursor_state();
    let settings = Settings {
        white: Some(203),
        frame_average: None,
        peak: Some(1000.),
        min: None,
        edid_primaries: None,
        tuning: Default::default(),
        monitor: Default::default(),
    };
    start_with_target(&mut state, settings, Pixels::Pending);
    (display, state, Box::new(client))
}

fn setup_hdr_surface(state: &mut State, index: usize, rect: Rect, alpha: bool) {
    let pq = ColorDescription {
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
    pixels.as_chunks_mut::<4>().0.fill([0x90, 0x90, 0x90, 0xff]);

    surface.image.pixels = pixels;
    surface.image.solid_rows = vec![None; rect.h as usize];
    surface.hints.color = Some(Box::new(SurfaceColor::described_for_test(pq)));
    surface.damage.add(Rect::new(0, 0, rect.w, rect.h));
    wm_commit_pixels::hdr_import::import(state, index);
    state.dirty.add(rect);
}

fn attach_preview_stream(
    display: &Display<State>,
    state: &mut State,
    target_index: usize,
    fourcc: u32,
) {
    let target = &mut state.surfaces[target_index];
    target.mapped = true;
    if target.image.w == 0 || target.image.h == 0 {
        target.image.w = 16;
        target.image.h = 16;
        target.rect = Some(Rect::new(0, 0, 16, 16));
        target.image.pixels = PixelStorage::new(16 * 16 * 4);
    }

    let source = ShareSource::Toplevel {
        handle: target.id,
        generation: Some(target.map_generation),
    };
    let client = target.obj.client().unwrap();
    let object = client
        .create_resource_from_objdata::<WmShareSessionV1, State>(
            &display.handle(),
            2,
            Arc::new(DummySession),
        )
        .unwrap();
    let Resolved::Area(area) = state.resolve(&source) else {
        panic!("mapped source")
    };

    let size = (area.w, area.h);
    let mut stream = Stream::new(1, object, client.id(), source, area, true, size, size);
    stream.purpose = Purpose::Preview;
    stream.ring = Some(Ring::allocate(1, size.0, size.1, false, fourcc).unwrap());
    state.capture.streams.push(stream);
    state.mark_captured();
}

fn attach_output_stream(display: &Display<State>, state: &mut State, fourcc: u32) {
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
    stream.ring = Some(Ring::allocate(1, 16, 16, false, fourcc).unwrap());
    state.capture.streams.push(stream);
}

#[stilra_unit::test]
fn preview_window_stream_keeps_unrelated_hdr_surface_direct() {
    let (display, mut state, _client) = hdr_state();
    let rect = Rect::new(20, 0, 8, 8);
    setup_hdr_surface(&mut state, 1, rect, false);
    attach_preview_stream(&display, &mut state, 0, XRGB8888);

    assert!(!state.capture.covers(rect));
    assert!(state.surfaces[0].captured);
    assert!(!state.surfaces[1].captured);

    plan(&mut state, None);
    let hdr = state.surfaces[1].image.hdr.as_ref().unwrap();
    assert_eq!(hdr.output_path(), Some(Path::Direct));
    assert!(!hdr.shadow.get());

    attach_output_stream(&display, &mut state, XRGB8888);
    assert!(state.capture.covers(rect));
    state.dirty.add(rect);
    plan(&mut state, None);
    let hdr = state.surfaces[1].image.hdr.as_ref().unwrap();
    assert_eq!(hdr.path.get(), Some(Path::Fallback));
    assert!(hdr.shadow.get());
    assert!(!hdr.stale);

    state.capture.streams.pop();
    attach_output_stream(&display, &mut state, XR30);
    assert!(!state.capture.covers(rect));
    state.dirty.add(rect);
    plan(&mut state, None);
    let hdr = state.surfaces[1].image.hdr.as_ref().unwrap();
    assert_eq!(hdr.output_path(), Some(Path::Direct));
    assert!(!hdr.shadow.get());
}

#[stilra_unit::test]
fn captured_visible_hdr_surface_keeps_direct_path_and_populates_shadow() {
    let (display, mut state, _client) = hdr_state();
    let rect = Rect::new(0, 0, 8, 8);
    setup_hdr_surface(&mut state, 1, rect, false);

    plan(&mut state, None);
    {
        let hdr = state.surfaces[1].image.hdr.as_ref().unwrap();
        assert_eq!(hdr.output_path(), Some(Path::Direct));
        assert!(!hdr.shadow.get());
        assert!(hdr.stale);
        assert!(state.surfaces[1].image.pixels.iter().all(|&b| b == 0));
    }

    attach_preview_stream(&display, &mut state, 1, XRGB8888);
    assert!(state.surfaces[1].captured);
    assert!(!state.capture.covers(rect));
    state.dirty.add(rect);
    plan(&mut state, None);
    {
        let hdr = state.surfaces[1].image.hdr.as_ref().unwrap();
        assert_eq!(hdr.output_path(), Some(Path::Direct));
        assert!(hdr.shadow.get());
        assert!(!hdr.stale);
        assert!(state.surfaces[1].image.pixels.iter().any(|&b| b != 0));
    }

    // A partial-damage commit while captured refreshes the shadow immediately.
    let before = state.surfaces[1].image.pixels[0..4].to_vec();
    wm_commit_pixels::hdr_import::begin(&mut state.surfaces[1]);
    state.surfaces[1].image.pixels[0..4].copy_from_slice(&[0xe0, 0xe0, 0xe0, 0xff]);
    state.surfaces[1].damage.clear();
    state.surfaces[1].damage.add(Rect::new(0, 0, 1, 1));
    wm_commit_pixels::hdr_import::import(&mut state, 1);
    assert_ne!(&state.surfaces[1].image.pixels[0..4], before.as_slice());
    assert!(!state.surfaces[1].image.hdr.as_ref().unwrap().stale);

    // Stopping capture drops the shadow requirement on the next plan.
    state.capture.streams.clear();
    state.mark_captured();
    assert!(!state.surfaces[1].captured);
    state.dirty.add(rect);
    plan(&mut state, None);
    assert!(!state.surfaces[1].image.hdr.as_ref().unwrap().shadow.get());
}

#[stilra_unit::test]
fn captured_translucent_hdr_surface_keeps_over_path_and_shadow() {
    let (display, mut state, _client) = hdr_state();
    let rect = Rect::new(0, 0, 8, 8);
    setup_hdr_surface(&mut state, 1, rect, true);
    attach_preview_stream(&display, &mut state, 1, XRGB8888);
    state.dirty.add(rect);

    plan(&mut state, None);
    let hdr = state.surfaces[1].image.hdr.as_ref().unwrap();
    assert_eq!(hdr.output_path(), Some(Path::Over));
    assert!(hdr.shadow.get());
    assert!(!hdr.stale);
    assert!(state.surfaces[1].image.pixels.iter().any(|&b| b != 0));
    assert!(
        state.surfaces[1]
            .image
            .solid_rows
            .iter()
            .all(|row| *row != Some([0; 4]))
    );
}

#[stilra_unit::test]
fn off_workspace_captured_hdr_surface_populates_shadow_after_hdr_inactive() {
    let (_display, mut state, _client) = hdr_state();
    let rect = Rect::new(0, 0, 8, 8);
    setup_hdr_surface(&mut state, 1, rect, false);
    plan(&mut state, None);

    // Leave workspace: HDR becomes inactive while shadow is still stale and blank.
    state.surfaces[1].rect = None;
    state.surfaces[1].visual = None;
    state.note_hdr_visibility();
    assert!(!state.hdr.active);
    assert!(state.surfaces[1].image.hdr.as_ref().unwrap().stale);
    assert!(state.surfaces[1].image.pixels.iter().all(|&b| b == 0));

    // A window capture opens on the off-workspace HDR window; panel redraws a rect.
    state.surfaces[1].captured = true;
    state.dirty.add(Rect::new(0, 0, 4, 4));
    plan(&mut state, None);

    let hdr = state.surfaces[1].image.hdr.as_ref().unwrap();
    assert!(hdr.shadow.get());
    assert!(!hdr.stale);
    assert!(state.surfaces[1].image.pixels.iter().any(|&b| b != 0));
    assert!(state.hdr.active);

    state.note_hdr_visibility();
    assert!(state.hdr.active);
}

#[stilra_unit::test]
fn reference_white_change_and_hdr_stop_remirror_cpu_shadow() {
    let (display, mut state, _client) = hdr_state();
    let rect = Rect::new(0, 0, 8, 8);
    setup_hdr_surface(&mut state, 1, rect, false);
    attach_output_stream(&display, &mut state, XRGB8888);
    state.dirty.add(rect);
    plan(&mut state, None);

    let at_203 = state.surfaces[1].image.pixels[0..4].to_vec();
    assert!(!state.surfaces[1].image.hdr.as_ref().unwrap().stale);

    // Raising output reference white to 604 nits invalidates the cached shadow and remirrors darker.
    set_reference_white(&mut state, 604);
    assert!(state.surfaces[1].image.hdr.as_ref().unwrap().stale);
    plan(&mut state, None);
    let at_604 = state.surfaces[1].image.pixels[0..4].to_vec();
    assert!(!state.surfaces[1].image.hdr.as_ref().unwrap().stale);
    assert!(
        at_604[0] < at_203[0],
        "expected darker shadow at 604 nits: {at_604:?} vs {at_203:?}"
    );

    // Stopping HDR invalidates again and restores the 203-nit SDR shadow.
    assert!(wm_color_ops::output_color::stop(&mut state).is_some());
    assert!(state.surfaces[1].image.hdr.as_ref().unwrap().stale);
    state.dirty.add(rect);
    plan(&mut state, None);
    assert!(!state.surfaces[1].image.hdr.as_ref().unwrap().stale);
    assert_eq!(&state.surfaces[1].image.pixels[0..4], at_203.as_slice());
}
