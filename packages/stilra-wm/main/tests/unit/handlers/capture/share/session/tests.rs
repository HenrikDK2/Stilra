use wayland_server::{DisplayHandle, Resource};
use wm_capture::content::Content;
use wm_capture_model::session::Session;
use wm_capture_model::source::{Resolved, ShareSource};
use wm_capture_model::stream::{Purpose, Stream};
use wm_capture_ops::flush::FlushCaptures as _;
use wm_capture_ops::indicator::IndicatorState as _;
use wm_capture_ops::jobs::{CaptureJobsDone as _, Owner};
use wm_capture_ops::pace::StreamPacing as _;
use wm_capture_ops::window::intake::WindowIntake as _;
use wm_capture_proto::Data;
use wm_capture_proto::share::ShareSessions as _;
use wm_capture_proto::share::protocol::wm_share_session_v1::WmShareSessionV1;
use wm_capture_proto::share::protocol::wm_share_source_v1::WmShareSourceV1;
use wm_capture_proto::share::session::retarget::SessionRetarget as _;
use wm_capture_proto::share::session::{PoolData, SessionData};
use wm_core::layout::Rect;
use wm_core::pixels::PixelStorage;
use wm_state::State;

use std::{sync::mpsc, time::Duration};
use wm_capture::ring::Ring;
use wm_capture_proto::share::protocol::wm_share_pool_v1::WmSharePoolV1;

fn window_stream(display: &DisplayHandle, state: &mut State) -> WmShareSessionV1 {
    let surface = &mut state.surfaces[1];
    surface.mapped = true;
    surface.image.alpha = false;
    surface.image.w = 64;
    surface.image.h = 32;
    surface.rect = Some(Rect::new(0, 0, 64, 32));
    surface.image.pixels = PixelStorage::new(64 * 32 * 4);
    let source = ShareSource::Toplevel {
        handle: surface.id,
        generation: Some(surface.map_generation),
    };
    let client = surface.obj.client().unwrap();
    let object = client
        .create_resource::<WmShareSessionV1, SessionData, State>(display, 2, SessionData(1))
        .unwrap();
    let area = state.resolve(&source);
    let Resolved::Area(area) = area else {
        panic!("mapped source")
    };
    let size = (area.w, area.h);
    let mut stream = Stream::new(
        1,
        object.clone(),
        client.id(),
        source,
        area,
        true,
        size,
        size,
    );
    stream.purpose = Purpose::Preview;
    state.capture.streams.push(stream);
    state.mark_captured();
    object
}

#[stilra_unit::test]
fn window_only_delivery_keeps_composition_and_its_source_without_global_cpu_pixels() {
    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let object = window_stream(&display.handle(), &mut state);
    assert!(!state.capture.reads_frame());
    assert!(state.capture.needs_composition());
    assert!(state.capture.blocks_direct());
    assert!(!state.capture.blocks_lazy());
    assert!(state.surfaces[1].captured);
    assert!(!state.surfaces[0].captured);

    state.capture.streams[0].paused = true;
    state.capture.private = true;
    state.sync_stream_states();
    assert!(!state.capture.reads_frame());
    assert!(state.capture.needs_composition());
    assert!(
        state.surfaces[1].captured,
        "resuming needs the same source pixels"
    );

    let output = ShareSource::Output {
        output: "WM-1".into(),
    };
    let client = state.surfaces[1].obj.client().unwrap();
    let source = client
        .create_resource::<WmShareSourceV1, Data<ShareSource>, State>(
            &display.handle(),
            1,
            Data(output),
        )
        .unwrap();
    state.dirty.clear();
    state.retarget(&object, 1, &source);
    assert!(state.capture.reads_frame());
    assert!(state.capture.blocks_lazy());
    assert!(!state.surfaces[1].captured);
    assert_eq!(state.dirty.iter().collect::<Vec<_>>(), [state.bounds()]);
}

#[stilra_unit::test]
fn mixed_output_cursor_and_indicator_guards_remain_independent() {
    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    window_stream(&display.handle(), &mut state);
    state
        .capture
        .sessions
        .push(Session::new(2, None, Content::Cursor));
    assert!(!state.capture.reads_frame());
    assert!(!state.capture.blocks_lazy());
    state
        .capture
        .sessions
        .push(Session::new(3, None, Content::Output { cursor: false }));
    assert!(state.capture.reads_frame());
    assert!(state.capture.blocks_lazy());
    state.capture.sessions.pop();

    state.capture.streams[0].purpose = Purpose::Stream;
    state.consent.share.settings.border = true;
    state.prepare_share_indicator();
    assert!(!state.capture.indicator.strips.is_empty());
    assert!(state.capture.blocks_direct());
    assert!(
        state.capture.blocks_lazy(),
        "the indicator guard stays unchanged"
    );
    assert!(
        !state.capture.reads_frame(),
        "the indicator is display-only"
    );

    state.capture.streams.clear();
    state.prepare_share_indicator();
    assert!(
        !state.capture.needs_composition(),
        "only the cursor session remains"
    );
    assert!(!state.capture.blocks_direct());
    assert!(!state.capture.blocks_lazy());
}

#[stilra_unit::test]
fn remapped_generation_does_not_inherit_the_capture_reader() {
    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    window_stream(&display.handle(), &mut state);
    let source = state.capture.streams[0].source.clone();
    assert!(matches!(state.resolve(&source), Resolved::Area(_)));
    state.surfaces[1].map_generation += 1;
    state.mark_captured();
    assert!(!state.surfaces[1].captured);
    assert!(matches!(state.resolve(&source), Resolved::Gone));
    assert!(
        !state.capture.reads_frame(),
        "a closed window keeps no output image"
    );
}

fn finish_copy(state: &mut State) {
    for _ in 0..100 {
        state.capture_jobs_ready();
        if state.capture.streams[0].copying.is_none() {
            return;
        }
        state.sync.poll.wait_timeout(10).unwrap();
    }
    panic!("the capture worker did not finish");
}

fn assert_card(state: &State, pixel: [u8; 4]) {
    let ring = state.capture.streams[0].ring.as_ref().unwrap();
    let mut row = vec![0; ring.width as usize * 4];
    for y in 0..ring.height {
        ring.slots[0].target.read_span(0, y, &mut row).unwrap();
        assert!(row.as_chunks::<4>().0.iter().all(|actual| actual == &pixel));
    }
}

/// A real slot write queues behind a held worker. Changing the source while the
/// lease is in flight must discard its pixels before sending the replacement card.
fn crossing_source_change(change: fn(&mut State), expected: [u8; 4]) {
    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    window_stream(&display.handle(), &mut state);
    state.frame = PixelStorage::default();
    state.surfaces[1].image.pixels.fill(0xbb);
    let client = state.surfaces[1].obj.client().unwrap();
    let pool = client
        .create_resource::<WmSharePoolV1, PoolData, State>(&display.handle(), 1, PoolData(1))
        .unwrap();
    let mut ring = Ring::allocate(2, 64, 32, false, wm_capture_model::stream::XRGB8888).unwrap();
    assert!(ring.arm(0).is_ok());
    state.capture.streams[0].pool = Some(pool);
    state.capture.streams[0].ring = Some(ring);
    let (started, running) = mpsc::channel();
    let (release, held) = mpsc::channel();
    state
        .capture
        .jobs
        .spawn(&state.sync.poll, Owner::Release, move || {
            started.send(()).unwrap();
            held.recv().unwrap();
            Ok(())
        })
        .unwrap();
    running.recv_timeout(Duration::from_secs(1)).unwrap();
    state.dirty.clear();
    state.flush_capture();
    let queued = state.capture.streams[0].copying.is_some();
    // Release even if setup failed, so a failed assertion cannot strand the worker.
    if !queued {
        release.send(()).unwrap();
    }
    assert!(
        queued,
        "the window copy must use the worker and its source lease"
    );
    change(&mut state);
    release.send(()).unwrap();
    finish_copy(&mut state);
    assert_eq!(
        state.capture.streams[0].seq, 0,
        "stale source pixels must not send ready"
    );
    assert!(state.frame.is_empty(), "the worker needs no output frame");
    state.dirty.clear();
    state.flush_capture();
    finish_copy(&mut state);
    assert_eq!(state.capture.streams[0].seq, 1);
    assert_card(&state, expected);
}

#[stilra_unit::test]
fn private_transition_discards_an_in_flight_window_copy_without_output_pixels() {
    crossing_source_change(
        |state| {
            state.capture.private = true;
            state.sync_stream_states();
        },
        [0x20, 0x20, 0x20, 255],
    );
}

#[stilra_unit::test]
fn remap_discards_an_in_flight_window_copy_without_output_pixels() {
    crossing_source_change(
        |state| {
            state.surfaces[1].map_generation += 1;
            state.mark_captured();
        },
        [0x10, 0x10, 0x10, 255],
    );
}

#[stilra_unit::test]
fn covers_ignores_window_streams_and_xr30_outputs() {
    let (display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let area = state.bounds();
    let object = window_stream(&display.handle(), &mut state);

    assert!(!state.capture.covers(area));

    let sdr_ring = Ring::allocate(1, 64, 32, false, wm_capture_model::stream::XRGB8888).unwrap();
    state.capture.streams[0].ring = Some(sdr_ring);
    assert!(
        !state.capture.covers(area),
        "window preview stream with SDR ring must not cover output area"
    );

    let output = ShareSource::Output {
        output: "WM-1".into(),
    };
    let client = state.surfaces[1].obj.client().unwrap();
    let source = client
        .create_resource::<WmShareSourceV1, Data<ShareSource>, State>(
            &display.handle(),
            1,
            Data(output),
        )
        .unwrap();
    state.retarget(&object, 1, &source);
    assert!(state.capture.covers(area));
    assert!(!state.capture.covers(Rect::default()));

    let xr30_ring = Ring::allocate(1, 64, 32, false, wm_render::hdr_stream::XR30).unwrap();
    state.capture.streams[0].ring = Some(xr30_ring);
    assert!(!state.capture.covers(area));

    state
        .capture
        .sessions
        .push(Session::new(2, None, Content::Cursor));
    assert!(!state.capture.covers(area));

    state
        .capture
        .sessions
        .push(Session::new(3, None, Content::Output { cursor: false }));
    assert!(state.capture.covers(area));
}
