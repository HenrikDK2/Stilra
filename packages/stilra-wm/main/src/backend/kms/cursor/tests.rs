use super::flip::commit_plane_visibility;
use super::*;
use crate::commit::cursor_surface::CursorSurfaceStateOps as _;

#[stilra_unit::test]
fn only_an_explicitly_hidden_pointer_can_move_without_a_frame() {
    let (_display, mut state, _client) = super::super::cursor_state();
    let surface = state.pointer.cursor.source.clone();
    assert!(state.cursor_motion_needs_frame());
    state.pointer.cursor.source.as_mut().unwrap().surface = None;
    let generation = state.pointer.cursor.generation();
    state.apply_client_cursor();
    assert_ne!(state.pointer.cursor.generation(), generation);
    assert!(!state.cursor_motion_needs_frame());
    state.pointer.cursor.source = surface;
    assert!(state.cursor_motion_needs_frame());
}

#[stilra_unit::test]
fn cursor_refusal_recovers_via_cursor_in_software_check_after_move() {
    let (_display, mut state, _client) = super::super::cursor_state();
    let model: crate::render::planes::PlaneModel = "default".parse().unwrap();
    state.direct.planes = Some(crate::render::planes::Planner::new(model));
    let size = (64, 64);
    let rect = state.kms_cursor_rect(size);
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

#[stilra_unit::test]
fn sanitize_cursor_size_bounds_extreme_and_zero_capabilities() {
    assert_eq!(sanitize_cursor_size(None), LEGACY_SIZE);
    assert_eq!(sanitize_cursor_size(Some((0, 64))), LEGACY_SIZE);
    assert_eq!(sanitize_cursor_size(Some((64, 0))), LEGACY_SIZE);
    assert_eq!(
        sanitize_cursor_size(Some((MAX_CURSOR_SIZE + 1, 64))),
        LEGACY_SIZE
    );
    assert_eq!(sanitize_cursor_size(Some((u64::MAX, 64))), LEGACY_SIZE);
    assert_eq!(sanitize_cursor_size(Some((256, 256))), (256, 256));
}

#[stilra_unit::test]
fn validate_pitch_rejects_short_rows() {
    assert!(validate_pitch((64, 64), 64 * 4 - 4).is_err());
    assert_eq!(validate_pitch((64, 64), 64 * 4).unwrap(), 256);
    assert_eq!(validate_pitch((64, 64), 512).unwrap(), 512);
}

#[stilra_unit::test]
fn event_time_us_saturates_extreme_and_negative_timestamps() {
    let huge = stilra_sys_display::evdev::InputEvent {
        seconds: i64::MAX,
        microseconds: 999_999,
        ..Default::default()
    };
    assert_eq!(super::super::routed::event_time_us(&huge), i64::MAX as u64);

    let negative = stilra_sys_display::evdev::InputEvent {
        seconds: -5,
        microseconds: 100,
        ..Default::default()
    };
    assert_eq!(super::super::routed::event_time_us(&negative), 0);
}

#[stilra_unit::test]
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
