use super::*;
use stilra_color::pq_encode;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wm::testing::internals::commit::apply::ApplyStateOps as _;
use wm_buffer::{dmabuf::Image, staged::Update};
use wm_color_ops::color_control::set_reference_white;
use wm_color_ops::hdr_switch::reapply_hdr;
use wm_color_ops::output_color;
use wm_commit_pixels::dmabuf::half::DmabufHalfStateOps as _;
use wm_core::config::HdrMode;
use wm_hdr::visibility::HdrState;
use wm_window::outputs::add_outputs;

fn dmabuf_resource(
    display: &Display<State>,
    state: &State,
    index: usize,
    size: (i32, i32),
    format: [u8; 4],
) -> WlBuffer {
    let client = state.surfaces[index].obj.client().unwrap();
    let mut image = Image::unmapped_for_test();
    image.format = format;
    (image.width, image.height) = size;
    client
        .create_resource::<WlBuffer, _, State>(&display.handle(), 1, image)
        .unwrap()
}

fn pq_ten_bit_pixels((w, h): (i32, i32), nits: f32) -> Vec<u8> {
    let code = (pq_encode(nits) * 1023.).round().clamp(0., 1023.) as u32;
    let word = (3u32 << 30) | (code << 20) | (code << 10) | code;
    (0..(w * h) as usize)
        .flat_map(|_| word.to_le_bytes())
        .collect()
}

fn setup_scrgb_half_float(
    display: &Display<State>,
    state: &mut State,
    index: usize,
    rect: Rect,
) -> WlBuffer {
    let buffer = dmabuf_resource(display, state, index, (rect.w, rect.h), *b"AB4H");
    let surface = &mut state.surfaces[index];
    surface.mapped = true;
    surface.rect = Some(rect);
    surface.decoration.border = false;
    surface.image.w = rect.w;
    surface.image.h = rect.h;
    surface.image.alpha = false;
    surface.image.ten_bit = true;
    surface.image.pixels = PixelStorage::new((rect.w * rect.h * 4) as usize);
    surface.image.solid_rows = vec![None; rect.h as usize];
    surface.dma.current = Some(buffer.clone());
    surface.hints.color = Some(Box::new(SurfaceColor::described_for_test(
        ColorDescription::scrgb(),
    )));
    buffer
}

#[stilra_unit::test]
fn bufferless_commit_preserves_landed_scrgb_read_white_and_shadow() {
    let (display, mut state, _client) = hdr_state();
    set_reference_white(&mut state, 604);
    let rect = Rect::new(0, 0, 8, 8);
    let buffer = setup_scrgb_half_float(&display, &mut state, 1, rect);
    attach_preview_stream(&display, &mut state, 1, XRGB8888);

    // 0.5 linear scRGB anchored at 604 nits = 302 nits -> mid-gray (~188) in SDR sRGB.
    let pq_302 = pq_ten_bit_pixels((8, 8), 302.);
    state.land_half_float(1, &buffer, &pq_302, 604., State::capture_commit);
    let at_604 = state.surfaces[1].image.pixels[0..4].to_vec();
    assert!(
        (175..=200).contains(&at_604[0]),
        "expected mid-gray shadow at 604-nit white, got {at_604:?}"
    );
    assert_eq!(
        state.surfaces[1].image.hdr.as_ref().unwrap().read_white(),
        Some(604.)
    );

    // Stopping HDR lowers target white to 203 nits and marks the shadow stale.
    assert!(output_color::stop(&mut state).is_some());
    assert!(state.surfaces[1].image.hdr.as_ref().unwrap().stale);

    // A bufferless commit preserves the landed PQ raw pixels and read_white without blowing up.
    state.surfaces[1].staged.buffer = Update::Preserve;
    state.apply_commit(1);
    let hdr = state.surfaces[1].image.hdr.as_ref().unwrap();
    assert_eq!(hdr.read_white(), Some(604.));
    assert!(!hdr.stale);
    assert_eq!(
        &state.surfaces[1].image.pixels[0..4],
        at_604.as_slice(),
        "bufferless commit must keep shadow anchored to baked read_white"
    );

    // A fresh import (new buffer) clears read_white and remirrors against current target white.
    wm_commit_pixels::hdr_import::begin(&mut state.surfaces[1]);
    wm_commit_pixels::hdr_import::import(&mut state, 1);
    let hdr = state.surfaces[1].image.hdr.as_ref().unwrap();
    assert_eq!(hdr.read_white(), None);
    assert!(
        state.surfaces[1].image.pixels[0] > 235,
        "fresh import against 203-nit white should brighten 302-nit PQ pixels: {:?}",
        &state.surfaces[1].image.pixels[0..4]
    );
}

#[stilra_unit::test]
fn land_half_float_inflight_white_mismatch_captures_baked_brightness_and_reschedules() {
    let (display, mut state, _client) = hdr_state();
    // Output white already changed from 604 -> 203 while read_pq was in flight.
    let rect = Rect::new(0, 0, 8, 8);
    let buffer = setup_scrgb_half_float(&display, &mut state, 1, rect);
    attach_preview_stream(&display, &mut state, 1, XRGB8888);

    let pq_302 = pq_ten_bit_pixels((8, 8), 302.);
    let mut reread = Vec::new();
    let mut shadow_at_capture = Vec::new();

    state.land_half_float_with(
        1,
        &buffer,
        &pq_302,
        604.,
        (State::capture_commit, |state: &mut State, index| {
            reread.push(index);
            shadow_at_capture = state.surfaces[index].image.pixels[0..4].to_vec();
            assert_eq!(
                state.surfaces[index]
                    .image
                    .hdr
                    .as_ref()
                    .unwrap()
                    .read_white(),
                Some(604.)
            );
            assert!(wm_gpu_frame::dmabuf::pq_read::reread_half_float_with(
                state,
                index,
                |_, _, _| { true }
            ));
        }),
    );

    assert_eq!(reread, [1]);
    assert!(
        (175..=200).contains(&shadow_at_capture[0]),
        "capture_commit must see shadow mirrored against baked 604-nit white, got {shadow_at_capture:?}"
    );
    let hdr = state.surfaces[1].image.hdr.as_ref().unwrap();
    assert!(
        hdr.is_gpu(),
        "rescheduled reread must return surface to GPU sampling"
    );
    assert_eq!(hdr.read_white(), None);

    // Landing with matching output white (203 on 203) records read_white without rescheduling.
    let pq_101 = pq_ten_bit_pixels((8, 8), 101.5);
    reread.clear();
    state.land_half_float_with(
        1,
        &buffer,
        &pq_101,
        203.,
        (State::capture_commit, |_: &mut State, index| {
            reread.push(index)
        }),
    );
    assert!(reread.is_empty());
    let hdr = state.surfaces[1].image.hdr.as_ref().unwrap();
    assert!(!hdr.is_gpu());
    assert_eq!(hdr.read_white(), Some(203.));
}

#[stilra_unit::test]
fn reread_half_float_and_off_workspace_return_transition_landed_surface_to_gpu() {
    let (display, mut state, _client) = hdr_state();
    set_reference_white(&mut state, 604);
    let rect = Rect::new(0, 0, 8, 8);
    let half_buf = setup_scrgb_half_float(&display, &mut state, 1, rect);
    let xrgb_buf = dmabuf_resource(&display, &state, 1, (8, 8), *b"XR24");
    let pq_302 = pq_ten_bit_pixels((8, 8), 302.);
    state.land_half_float(1, &half_buf, &pq_302, 604., State::capture_commit);

    // Non-half-float or missing buffer is rejected without calling adopt.
    state.surfaces[1].dma.current = Some(xrgb_buf);
    let mut called = false;
    assert!(!wm_gpu_frame::dmabuf::pq_read::reread_half_float_with(
        &mut state,
        1,
        |_, _, _| {
            called = true;
            true
        }
    ));
    assert!(!called);

    state.surfaces[1].dma.current = None;
    assert!(!wm_gpu_frame::dmabuf::pq_read::reread_half_float_with(
        &mut state,
        1,
        |_, _, _| {
            called = true;
            true
        }
    ));
    assert!(!called);

    // Failed adopt leaves landed half-float pixels and read_white untouched.
    state.surfaces[1].dma.current = Some(half_buf.clone());
    state.dirty.clear();
    assert!(!wm_gpu_frame::dmabuf::pq_read::reread_half_float_with(
        &mut state,
        1,
        |_, _, _| false
    ));
    assert!(!state.surfaces[1].image.hdr.as_ref().unwrap().is_gpu());
    assert_eq!(
        state.surfaces[1].image.hdr.as_ref().unwrap().read_white(),
        Some(604.)
    );
    assert!(state.dirty.is_empty());

    // Move off-workspace while output white changes to 203 nits: no reread while hidden.
    state.surfaces[1].rect = None;
    state.surfaces[1].visual = None;
    state.note_hdr_visibility();
    set_reference_white(&mut state, 203);
    assert!(state.surfaces[1].image.hdr.as_ref().unwrap().stale);
    let mut triggered = Vec::new();
    wm_hdr::gpu::reread_stale_half_floats(&mut state, |_, index| {
        triggered.push(index);
        true
    });
    assert!(triggered.is_empty());

    // Returning on-screen triggers reread_stale_half_floats and transitions back to GPU sampling.
    state.surfaces[1].rect = Some(rect);
    state.note_hdr_visibility();
    state.dirty.clear();
    wm_hdr::gpu::reread_stale_half_floats(&mut state, |state, index| {
        triggered.push(index);
        wm_gpu_frame::dmabuf::pq_read::reread_half_float_with(state, index, |_, _, _| true)
    });
    assert_eq!(triggered, [1]);
    let hdr = state.surfaces[1].image.hdr.as_ref().unwrap();
    assert!(hdr.is_gpu());
    assert_eq!(hdr.read_white(), None);
    assert!(hdr.native().0.is_empty());
    assert_eq!(hdr.native().2, &ColorDescription::scrgb());
    assert!(!state.dirty.is_empty());
}

#[stilra_unit::test]
fn reapply_hdr_mixed_per_output_toggle_invalidates_shadows() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    add_outputs(&mut state, 1);
    state.outputs[0].canvas = Rect::new(0, 0, 16, 16);
    state.outputs[1].canvas = Rect::new(16, 0, 16, 16);
    state.hdr.per_output = Some(true);

    let settings = Settings {
        white: Some(604),
        frame_average: None,
        peak: Some(1000.),
        min: None,
        edid_primaries: None,
        tuning: Default::default(),
        monitor: Default::default(),
    };
    reapply_hdr(&mut state, &settings);
    assert!(state.render.output_color.is_some());
    assert!(!state.mixed_hdr());

    let rect = Rect::new(0, 0, 8, 8);
    setup_hdr_surface(&mut state, 1, rect, false);
    state.surfaces[1].captured = true;
    state.dirty.add(rect);
    plan(&mut state, None);
    assert!(!state.surfaces[1].image.hdr.as_ref().unwrap().stale);
    let at_604 = state.surfaces[1].image.pixels[0..4].to_vec();

    // Toggle output 0 off while output 1 stays HDR -> mixed HDR must invalidate shadows.
    let left = state.outputs[0].name.clone();
    state.hdr.overrides.push((left, HdrMode::Off));
    reapply_hdr(&mut state, &settings);
    assert!(state.mixed_hdr());
    assert!(
        state.surfaces[1].image.hdr.as_ref().unwrap().stale,
        "mixed-HDR per-output toggle must invalidate cached HDR shadows"
    );

    state.dirty.add(rect);
    plan(&mut state, None);
    let at_203 = state.surfaces[1].image.pixels[0..4].to_vec();
    assert!(!state.surfaces[1].image.hdr.as_ref().unwrap().stale);
    assert!(
        at_203[0] > at_604[0],
        "toggling output 0 to SDR must brighten shadow from 604 to 203 nits: {at_203:?} vs {at_604:?}"
    );

    // Toggling output 0 back to HDR also invalidates and restores the 604-nit shadow.
    state.hdr.overrides.clear();
    reapply_hdr(&mut state, &settings);
    assert!(!state.mixed_hdr());
    assert!(state.surfaces[1].image.hdr.as_ref().unwrap().stale);
    state.dirty.add(rect);
    plan(&mut state, None);
    assert_eq!(&state.surfaces[1].image.pixels[0..4], at_604.as_slice());
}
