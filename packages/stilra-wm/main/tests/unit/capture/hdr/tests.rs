use std::{sync::mpsc, time::Duration};
use wm_capture::content::Content;
use wm_capture_model::session::Session;
use wm_capture_model::trace::StopReason;
use wm_capture_model::window::Window;
use wm_capture_ops::flush::FlushCaptures as _;
use wm_capture_ops::jobs::{Finished, Owner};
use wm_capture_ops::lifecycle::CaptureLifecycle as _;
use wm_color_ops::output_color::Settings;
use wm_core::layout::Rect;
use wm_core::pixels::Pixels;
use wm_dispatch_base::output_cycle::size::frame_bytes;
use wm_render::capture_hdr::HdrCapture as _;
use wm_state::State;

/// A marker after all current work proves how many release jobs were submitted.
fn finished(state: &mut State) -> Vec<Finished> {
    let marker = Owner::Pool(u32::MAX, u32::MAX);
    state
        .capture
        .jobs
        .spawn(&state.sync.poll, marker, || Ok(()))
        .unwrap();
    let mut results = Vec::new();

    for _ in 0..100 {
        state.capture.jobs.finished(&mut results);
        if results.iter().any(|done| done.owner == marker) {
            return results;
        }
        state.sync.poll.wait_timeout(10).unwrap();
    }
    panic!("capture worker did not finish");
}

fn releases(results: &[Finished]) -> usize {
    results
        .iter()
        .filter(|done| done.owner == Owner::Release)
        .count()
}

#[stilra_unit::test]
fn inactive_capture_releases_reserved_hdr_capacity_once() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    state.capture.hdr_bytes = Vec::with_capacity(4096);
    assert!(!state.capture.active());
    assert!(state.capture.hdr_bytes.is_empty());

    for _ in 0..3 {
        state.flush_capture();
    }

    assert_eq!(state.capture.hdr_bytes.capacity(), 0);
    assert_eq!(releases(&finished(&mut state)), 1);
    state.flush_capture();
    assert_eq!(releases(&finished(&mut state)), 0);
}

#[stilra_unit::test]
fn window_and_cursor_readers_do_not_retain_hdr_scratch() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let surface = &mut state.surfaces[1];
    surface.mapped = true;
    surface.image.w = 64;
    surface.image.h = 32;
    let mut window = Session::new(1, None, Content::Output { cursor: false });
    window.window = Some(Box::new(Window::new(
        (surface.id, surface.map_generation),
        Rect::new(0, 0, 64, 32),
    )));
    state.capture.sessions.push(window);
    state
        .capture
        .sessions
        .push(Session::new(2, None, Content::Cursor));
    state.capture.hdr_bytes = vec![0x5a; 4096];
    assert!(state.capture.active());
    assert!(!state.capture.reads_frame());

    state.flush_capture();

    assert_eq!(state.capture.sessions.len(), 2);
    assert_eq!(state.capture.hdr_bytes.capacity(), 0);
    assert_eq!(releases(&finished(&mut state)), 1);
}

#[stilra_unit::test]
fn continuing_sdr_output_reader_keeps_the_complete_hdr_cache() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let mut session = Session::new(1, None, Content::Output { cursor: false });
    session.held = true;
    assert!(!session.wants_hdr());
    state.capture.sessions.push(session);
    state.capture.hdr_bytes = (0..4096)
        .map(|index| (index ^ (index >> 8)) as u8)
        .collect();
    let original = state.capture.hdr_bytes.clone();
    let capacity = state.capture.hdr_bytes.capacity();
    state.capture.private = true;

    for _ in 0..3 {
        state.flush_capture();
    }

    assert_eq!(state.capture.hdr_bytes, original);
    assert_eq!(state.capture.hdr_bytes.capacity(), capacity);
    assert_eq!(releases(&finished(&mut state)), 0);
}

#[stilra_unit::test]
fn unused_hdr_release_waits_behind_busy_capture_work() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let (started, running) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let blocker = Owner::Session(u32::MAX);
    state
        .capture
        .jobs
        .spawn(&state.sync.poll, blocker, move || {
            started.send(()).unwrap();
            held.recv_timeout(Duration::from_secs(2)).unwrap();
            Ok(())
        })
        .unwrap();
    running.recv_timeout(Duration::from_secs(1)).unwrap();
    state.capture.hdr_bytes = vec![0x91; 4096];
    state.flush_capture();
    state.flush_capture();
    let mut early = Vec::new();
    state.capture.jobs.finished(&mut early);
    release.send(()).unwrap();

    assert!(early.is_empty());
    assert_eq!(state.capture.hdr_bytes.capacity(), 0);
    let results = finished(&mut state);
    assert_eq!(results[0].owner, blocker);
    assert_eq!(results[1].owner, Owner::Release);
    assert_eq!(releases(&results), 1);
}

#[stilra_unit::test]
fn resumed_readable_hdr_fill_replaces_every_pixel() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let words: Vec<u32> = (0..frame_bytes(&state) / 4)
        .map(|index| 0x1550_0300 + index as u32)
        .collect();
    let settings = Settings {
        white: Some(203),
        frame_average: None,
        peak: Some(1000.),
        min: None,
        edid_primaries: None,
        tuning: Default::default(),
        monitor: Default::default(),
    };
    wm_color_ops::output_color::start_with_target(
        &mut state,
        settings,
        Pixels::Memory(words.clone().into()),
    );
    state.start_capture(1, None, Content::Output { cursor: false }, None);
    assert!(state.fill_hdr_bytes());
    assert_eq!(state.capture.hdr_bytes.len(), words.len() * 4);
    state.end_capture(1, StopReason::Client);
    state.flush_capture();
    assert_eq!(state.capture.hdr_bytes.capacity(), 0);
    assert_eq!(releases(&finished(&mut state)), 1);

    let output = state.render.output_color.as_mut().unwrap();
    let Pixels::Memory(current) = &mut output.pixels else {
        panic!("readable HDR fixture")
    };
    let previous_reader = current.clone();
    for word in std::sync::Arc::make_mut(current) {
        *word ^= 0x2aa0_00ff;
    }
    state.start_capture(2, None, Content::Output { cursor: false }, None);
    assert!(state.fill_hdr_bytes());

    for (bytes, word) in state
        .capture
        .hdr_bytes
        .as_chunks::<4>()
        .0
        .iter()
        .zip(&words)
    {
        assert_eq!(*bytes, (word ^ 0x2aa0_00ff).to_le_bytes());
    }
    assert_eq!(state.capture.hdr_bytes.len(), words.len() * 4);
    assert_eq!(&**previous_reader, &words);
    assert_eq!(releases(&finished(&mut state)), 0);
}
