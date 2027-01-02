//! A fullscreen change keeps its stretched last frame until the client answers
//! the new size, so a slow client never shows the old buffer at its old offset.
use wm_core::config::Curve;
use wm_core::layout::Rect;
use wm_render::animation::advance::AnimationAdvanceState as _;
use wm_state::State;
use wm_state::anim::{Clock, HOLD_NS, Track};
use wm_view_model::animation_path::Path;

const START: u64 = 1_000_000_000;
const DURATION: u64 = 100_000_000;

fn start(state: &mut State, full: Rect, from: Rect) {
    let surface = &mut state.surfaces[1];
    surface.rect = Some(full);
    surface.size.configured(true, 7);

    let clock = Clock {
        start: START,
        duration: DURATION,
        curve: Curve::Linear,
    };

    state.render.anim.start(Track {
        id: surface.id,
        kind: "retile",
        clock,
        path: Path::Move { from },
        hold_until: Some(START + DURATION + HOLD_NS),
    });
}

/// Where the window draws, and whether its last buffer is stretched over it.
fn drawn(state: &State) -> Option<(Rect, bool)> {
    state.surfaces[1].visual.map(|v| (v.tile, v.stretch))
}

#[stilra_unit::test]
fn slow_client_keeps_the_stretched_frame_on_the_fullscreen_rect() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    state.model.set_fullscreen(state.surfaces[1].id, true);
    let (full, from) = (Rect::new(0, 0, 5120, 1440), Rect::new(40, 30, 800, 600));
    start(&mut state, full, from);

    state.animate(START + DURATION / 2);
    let (tile, stretch) = drawn(&state).unwrap();
    assert!(
        stretch && tile != from && tile != full,
        "mid-flight {tile:?}"
    );

    // Past the clock the client still owes the size: hold the full rect, never
    // the old size at the old offset.
    state.animate(START + DURATION + 50_000_000);
    assert_eq!(drawn(&state), Some((full, true)));
    assert!(state.render.anim.active());

    // Ack and commit release it.
    state.surfaces[1].size.acked(7);
    assert!(state.surfaces[1].size.committed());
    state.animate(START + DURATION + 60_000_000);
    assert_eq!(drawn(&state), None);
    assert!(!state.render.anim.active());
}

#[stilra_unit::test]
fn silent_client_times_out() {
    let (_display, mut state, _client) = crate::backend::kms::tests::timing::cursor_state();
    let (full, from) = (Rect::new(0, 0, 5120, 1440), Rect::new(40, 30, 800, 600));
    start(&mut state, full, from);

    state.animate(START + DURATION + HOLD_NS - 1);
    assert_eq!(drawn(&state), Some((full, true)));

    state.animate(START + DURATION + HOLD_NS);
    assert_eq!(drawn(&state), None);
    assert!(!state.render.anim.active());
}
