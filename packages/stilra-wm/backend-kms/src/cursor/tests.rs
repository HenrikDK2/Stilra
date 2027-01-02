use super::*;
use wm_commit_intake::cursor_surface::CursorSurfaceStateOps as _;

#[test]
fn only_an_explicitly_hidden_pointer_can_move_without_a_frame() {
    let (_display, mut state, _client) = wm_testbed::cursor_state();
    let surface = state.pointer.cursor.source.clone();
    assert!(cursor_motion_needs_frame(&state));
    state.pointer.cursor.source.as_mut().unwrap().surface = None;
    let generation = state.pointer.cursor.generation();
    state.apply_client_cursor();
    assert_ne!(state.pointer.cursor.generation(), generation);
    assert!(!cursor_motion_needs_frame(&state));
    state.pointer.cursor.source = surface;
    assert!(cursor_motion_needs_frame(&state));
}

#[test]
fn cursor_refusal_recovers_via_cursor_in_software_check_after_move() {
    let (_display, mut state, _client) = wm_testbed::cursor_state();
    let model: wm_kms_scanout::planes::PlaneModel = "default".parse().unwrap();
    state.direct.planes = Some(wm_kms_scanout::planes::Planner::new(model));
    let size = (64, 64);
    let rect = kms_cursor_rect(&state, size);
    let generation = state.pointer.cursor.generation();

    state
        .direct
        .planes
        .as_mut()
        .unwrap()
        .refuse_cursor(generation, rect);
    // Unchanged cursor stays in software mode.
    assert!(cursor_plane_refused(&mut state, size));
    assert!(state.direct.planes.as_ref().unwrap().cursor_refused());

    // Moving the pointer clears the refusal so the plane path recovers.
    state.pointer.hover.position.0 += 4.0;
    assert!(!cursor_plane_refused(&mut state, size));
    assert!(!state.direct.planes.as_ref().unwrap().cursor_refused());
}

#[test]
fn cursor_flip_state_and_visibility_roll_back_on_failed_commit() {
    let mut flip = FlipState::default();
    assert_eq!(flip.shown, 0);

    // Stage generation 1 into hidden buffer 1; commit fails -> shown stays 0.
    assert_eq!(flip.stage(1, None), Some(1));
    flip.committed(false);
    assert_eq!(flip.shown, 0);
    assert_eq!(flip.generation, 0);

    // Retry generation 1 still writes hidden buffer 1 (never overwrites live buffer 0).
    assert_eq!(flip.stage(1, None), Some(1));
    flip.committed(true);
    assert_eq!(flip.shown, 1);
    assert_eq!(flip.generation, 1);

    // Same generation is a no-op.
    assert_eq!(flip.stage(1, None), None);

    // Visibility rollback keeps prior visible state and marks self.flip stale.
    let mut visible = true;
    let mut pending = Some(false);
    let mut flip_stale = false;
    commit_plane_visibility(&mut visible, &mut pending, &mut flip_stale, false, false);
    assert!(visible);
    assert_eq!(pending, None);
    assert!(flip_stale);

    // Successful modeset/bypassed commit promotes visibility and keeps flip_stale set.
    pending = Some(false);
    commit_plane_visibility(&mut visible, &mut pending, &mut flip_stale, true, true);
    assert!(!visible);
    assert!(flip_stale);
}
