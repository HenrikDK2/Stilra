use super::State;
use super::tests::setup_state;
use wm_core::layout::Rect;

#[test]
fn pending_callbacks_tracks_unoccluded_and_occluded_surfaces() {
    let mut h = setup_state(2, false);
    assert!(!h.state.pending_callbacks());

    h.state.surfaces[0].committed_callbacks = 1;
    assert!(h.state.pending_callbacks());

    // Cover surface 0 completely with an opaque higher-stack surface 1.
    let cover = Rect::new(0, 0, 800, 600);

    for (index, stack) in [(0, 0), (1, 1)] {
        let s = &mut h.state.surfaces[index];
        s.rect = Some(cover);
        s.image_w = cover.w;
        s.image_h = cover.h;
        s.alpha = false;
        s.border = false;
        s.stack = stack;
        s.stack_root = None;
    }

    h.state.dirty.clear();
    assert!(!h.state.pending_callbacks());
}

#[test]
fn surface_at_respects_stack_and_last_wins_ties() {
    let mut h = setup_state(2, false);
    let overlap = Rect::new(0, 0, 400, 400);
    let id0 = h.state.surfaces[0].id;
    let id1 = h.state.surfaces[1].id;

    for s in &mut h.state.surfaces {
        s.rect = Some(overlap);
        s.stack = 0;
        s.stack_root = None;
    }

    // Equal stack keys: later surface in `surfaces` wins (matches max_by_key).
    assert_eq!(h.state.input_target((20.0, 20.0)).unwrap().id, id1);

    // Higher surface stack wins.
    h.state.surfaces[0].stack = 1;
    assert_eq!(h.state.input_target((20.0, 20.0)).unwrap().id, id0);

    // Equal stack: floating window higher in `model.stack()` wins.
    h.state.surfaces[0].stack = 0;
    h.state.surfaces[0].stack_root = Some(id0);
    h.state.surfaces[1].stack_root = Some(id1);
    assert!(h.state.model.set_float(id1, true, overlap));
    assert!(h.state.model.set_float(id0, true, overlap));
    assert_eq!(h.state.input_target((20.0, 20.0)).unwrap().id, id0);
}

#[test]
fn deliver_hovered_motion_coalesces_in_place_and_flushes_latest() {
    let mut h = setup_state(1, false);
    let br = h.state.surfaces[0].buffer_rect();
    let (x, y) = (f64::from(br.x + 10), f64::from(br.y + 10));

    h.state.motion(10, x, y);
    h.state.motion(11, x + 5.0, y);
    h.state.motion(12, x + 15.0, y);
    h.state.motion(13, x + 25.0, y);

    h.state.flush_motion();
    State::flush_wayland(&mut h.display).unwrap();
    h.sync();

    let last = h
        .client
        .motions
        .last()
        .copied()
        .expect("pointer motion delivered");
    assert_eq!(last.0, 13);
    assert!((last.1 - 35.0).abs() < 1e-3);
    assert!((last.2 - 10.0).abs() < 1e-3);
}

#[test]
fn before_draw_handles_inhibit_fullscreen_transitions() {
    let mut h = setup_state(1, true);
    let handle = h.display.handle();
    let id = h.state.surfaces[0].id;

    h.state.before_draw(&handle);
    assert!(!h.state.idle_was_inhibited());

    h.state.model.set_fullscreen(id, true);
    h.state.arrange();
    h.state.before_draw(&handle);
    assert!(h.state.idle_was_inhibited());

    h.state.model.set_fullscreen(id, false);
    h.state.arrange();
    h.state.before_draw(&handle);
    assert!(!h.state.idle_was_inhibited());
}
