//! What happens to a capture of one output when another one, or its own, comes or goes.

use super::LockedCapture;
use super::SHOWN;
use super::STALE;
use crate::capture::FlushCaptures as _;
use crate::capture::source::Resolved;
use crate::capture::source::ShareSource;
use crate::handlers::ShareSessions as _;
use crate::output::hotplug::apply_output_states;
use crate::output::output_scale::set_output_scales;
use crate::output::output_size::frame_bytes;
use crate::output::outputs::add_outputs;
use crate::render::views::ViewsState as _;
use crate::render::views::frame::ViewsFrameState as _;
use crate::state::State;
use wm_core::config::NamedOutput;

/// Two outputs of one size, and a captured frame waiting on the second.
fn capture_of_the_second() -> LockedCapture {
    let mut capture = LockedCapture::new(false);
    let state = &mut capture.state;
    let mut session = state.capture.sessions.pop().unwrap();
    add_outputs(state, 1);
    set_output_scales(state, None, &[], Default::default(), true);
    let second = &state.outputs[1];
    let (id, canvas) = (second.id, second.canvas);
    session.output = Some((id, canvas));
    session.frame.as_mut().unwrap().crop = canvas;
    state.capture.sessions.push(session);
    capture
}

fn unplug(state: &mut State, index: usize) {
    let mut settings = NamedOutput::new(&state.outputs[index].name);
    settings.enabled = Some(false);
    assert!(apply_output_states(state, &[settings]));
}

/// Paints the canvas: `SHOWN` on the output at `index`, something else on the others.
fn paint(state: &mut State, index: usize) {
    let shown = state.outputs[index].canvas;
    let width = state.w as usize;
    let len = frame_bytes(state);
    state.frame.resize_for_full_overwrite(len);
    state.frame.fill(0x11);
    for y in 0..shown.h as usize {
        let start = (y * width + shown.x as usize) * 4;
        state.frame[start..start + shown.w as usize * 4].fill(SHOWN);
    }
    state.dirty.clear();
}

#[stilra_unit::test]
fn a_capture_goes_on_when_another_output_goes_and_returns() {
    let mut capture = capture_of_the_second();
    let id = capture.state.capture.sessions[0].id;

    unplug(&mut capture.state, 0);
    paint(&mut capture.state, 0);
    capture.deliver();
    assert_eq!(capture.delivered(), 1);
    assert!(
        capture.pixels().iter().all(|&byte| byte == SHOWN),
        "its own output, now at the left edge"
    );

    assert!(apply_output_states(&mut capture.state, &[]));
    let session = &capture.state.capture.sessions[0];
    let second = &capture.state.outputs[1];
    assert_eq!(session.id, id);
    assert_eq!(session.output, Some((second.id, second.canvas)));
}

#[stilra_unit::test]
fn a_capture_ends_with_its_own_output() {
    let mut capture = capture_of_the_second();
    unplug(&mut capture.state, 1);
    assert!(capture.state.capture.sessions.is_empty());
    assert!(capture.pixels().iter().all(|&byte| byte == STALE));
}

#[stilra_unit::test]
fn a_share_follows_its_output_and_waits_while_that_is_away() {
    let mut capture = capture_of_the_second();
    let state = &mut capture.state;
    let source = ShareSource::Output {
        output: state.outputs[1].name.clone(),
    };
    let width = state.outputs[0].canvas.w;
    let left = |state: &State| match state.resolve(&source) {
        Resolved::Area(area) => Some(area.x),
        _ => None,
    };
    assert_eq!(left(state), Some(width));

    unplug(state, 0);
    assert_eq!(left(state), Some(0));
    assert!(apply_output_states(state, &[]));
    assert_eq!(left(state), Some(width));

    unplug(state, 1);
    assert_eq!(left(state), None);
    assert!(apply_output_states(state, &[]));
    assert_eq!(left(state), Some(width));
}

#[stilra_unit::test]
fn a_capture_waits_for_the_monitors_it_shows_only() {
    for whole in [false, true] {
        let mut capture = capture_of_the_second();
        let state = &mut capture.state;
        let ids: Vec<u32> = state.outputs.iter().map(|output| output.id).collect();
        state.split_views(&ids);
        paint(state, 1);
        for (id, moving) in [(ids[0], true), (ids[1], false)] {
            state.in_view(id, |state| {
                state.dirty.clear();
                if moving {
                    state.dirty.add(state.drawn_area());
                }
            });
        }
        if whole {
            state.capture.sessions[0].output = None;
        }

        state.flush_capture();
        let session = &capture.state.capture.sessions[0];
        let waits = session.copying.is_none() && session.frame.is_some();
        assert_eq!(waits, whole, "the whole desktop: {whole}");
    }
}
