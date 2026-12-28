use wm_core::layout::Rect;

#[stilra_unit::test]
fn needs_client_flush_skips_only_pure_coalesced_evdev_turns() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    state.dirty.clear();
    state.panel.dirty = false;
    let serial = state.serial;
    let seq = state.clock.seq;

    // Non-coalesced turn always flushes.
    assert!(state.needs_client_flush(serial, seq, true, false));

    // Pure coalesced-in-place evdev turn skips flush.
    state.pointer.motion.set_coalesced_in_place_for_test();
    assert!(!state.needs_client_flush(serial, seq, true, false));

    // Pending damage alone must not force an empty flush on a coalesced evdev turn.
    state.dirty.add(Rect::new(0, 0, 16, 16));
    state.pointer.motion.set_coalesced_in_place_for_test();
    assert!(!state.needs_client_flush(serial, seq, true, false));
    state.dirty.clear();

    // Active animation alone must not force an empty flush when no events were queued.
    state
        .session
        .idle
        .veil
        .fade_to(128, stilra_sys::time::monotonic_ns(), 100_000_000);
    assert!(state.any_animation_active());
    state.pointer.motion.set_coalesced_in_place_for_test();
    assert!(!state.needs_client_flush(serial, seq, true, false));
    state.session.idle.veil = Default::default();

    // Coalesced motion batched with touch/tablet/idle-resume MUST flush.
    state.pointer.motion.set_coalesced_in_place_for_test();
    state.pointer.motion.note_client_event();
    assert!(state.needs_client_flush(serial, seq, true, false));

    // If serial or clock.seq advanced, pointer frame queued, or non-evdev token ran, must flush.
    state.pointer.motion.set_coalesced_in_place_for_test();
    assert!(state.needs_client_flush(serial.wrapping_sub(1), seq, true, false));
    state.pointer.motion.set_coalesced_in_place_for_test();
    assert!(state.needs_client_flush(serial, seq.wrapping_sub(1), true, false));
    state.pointer.motion.set_coalesced_in_place_for_test();
    state.pointer.frame_queued.set(true);
    assert!(state.needs_client_flush(serial, seq, true, false));
    state.pointer.frame_queued.set(false);
    state.pointer.motion.set_coalesced_in_place_for_test();
    assert!(state.needs_client_flush(serial, seq, false, false));

    // Active capture must flush queued capture events even on coalesced evdev turns.
    let id = state.capture.allocate_id();
    state.capture.sessions.push(crate::capture::Session::new(
        id,
        None,
        crate::capture::Content::Output { cursor: false },
    ));
    state.pointer.motion.set_coalesced_in_place_for_test();
    assert!(state.needs_client_flush(serial, seq, true, false));
}

#[stilra_unit::test]
fn evdev_before_draw_quiet_skips_only_when_no_protocol_or_animation_work_pending() {
    let (display, mut state, _client) = crate::backend::kms::cursor_state();
    let handle = display.handle();

    // Initial pass syncs output globals and focused output announcement.
    state.before_draw(&handle);
    state.dirty.clear();
    state.pointer.motion.clear_coalesced_in_place();
    let serial = state.serial;
    let seq = state.clock.seq;

    // Non-coalesced or non-evdev pass must run before_draw.
    assert!(!state.evdev_quiet(true, serial, seq));
    state.pointer.motion.set_coalesced_in_place_for_test();
    assert!(!state.evdev_quiet(false, serial, seq));

    // Pure coalesced evdev pass skips before_draw even with pending damage.
    state.dirty.add(Rect::new(0, 0, 32, 32));
    assert!(state.evdev_quiet(true, serial, seq));

    // Active animation requires before_draw so animate() advances before backend::draw.
    state
        .session
        .idle
        .veil
        .fade_to(128, stilra_sys::time::monotonic_ns(), 100_000_000);
    assert!(!state.evdev_quiet(true, serial, seq));
    state.session.idle.veil = Default::default();

    // Panel dirty, foreign dirty, idle-away, and scheduled commits require before_draw.
    state.panel.dirty = true;
    assert!(!state.evdev_quiet(true, serial, seq));
    state.panel.dirty = false;

    state.shell.foreign.changed();
    assert!(!state.evdev_quiet(true, serial, seq));
    state.shell.foreign.dirty = false;

    state.sync.scheduler.queued = true;
    assert!(!state.evdev_quiet(true, serial, seq));
    state.sync.scheduler.queued = false;

    state.session.idle.outputs_off.push(1);
    assert!(!state.evdev_quiet(true, serial, seq));
    state.session.idle.outputs_off.clear();

    assert!(state.evdev_quiet(true, serial, seq));
}

#[stilra_unit::test]
fn before_draw_notes_client_events_when_flushing_panel_or_foreign_updates() {
    let (display, mut state, _client) = crate::backend::kms::cursor_state();
    let handle = display.handle();
    state.before_draw(&handle);
    state.dirty.clear();
    state.pointer.motion.clear_coalesced_in_place();
    let serial = state.serial;
    let seq = state.clock.seq;

    // Quiet before_draw on an active animation queues no client events and still skips flush.
    state
        .session
        .idle
        .veil
        .fade_to(128, stilra_sys::time::monotonic_ns(), 100_000_000);
    state.pointer.motion.set_coalesced_in_place_for_test();
    state.before_draw(&handle);
    assert!(!state.needs_client_flush(serial, seq, true, false));
    state.session.idle.veil = Default::default();

    // Panel updates flushed inside before_draw MUST force a client flush even after panel.dirty clears.
    state.panel.dirty = true;
    state.pointer.motion.set_coalesced_in_place_for_test();
    state.before_draw(&handle);
    assert!(!state.panel.dirty);
    assert!(state.needs_client_flush(serial, seq, true, false));

    // Foreign toplevel updates flushed inside before_draw MUST force a client flush.
    state.shell.foreign.changed();
    state.pointer.motion.set_coalesced_in_place_for_test();
    state.before_draw(&handle);
    assert!(!state.shell.foreign.dirty);
    assert!(state.needs_client_flush(serial, seq, true, false));
}

#[stilra_unit::test]
fn needs_client_flush_skips_quiet_maintenance_turns_only() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    state.dirty.clear();
    state.panel.dirty = false;
    let serial = state.serial;
    let seq = state.clock.seq;

    // Pure quiet maintenance-only wake skips both before_draw and flush.
    assert!(state.maintenance_quiet(serial, seq));
    assert!(!state.needs_client_flush(serial, seq, false, true));

    // Non-maintenance wake always flushes.
    assert!(state.needs_client_flush(serial, seq, false, false));

    // Queued client event, damage, panel update, serial/seq advance, or scheduled commit MUST flush.
    state.pointer.motion.note_client_event();
    assert!(state.needs_client_flush(serial, seq, false, true));

    state.dirty.add(Rect::new(0, 0, 8, 8));
    assert!(!state.maintenance_quiet(serial, seq));
    assert!(state.needs_client_flush(serial, seq, false, true));
    state.dirty.clear();

    state.panel.dirty = true;
    assert!(!state.maintenance_quiet(serial, seq));
    assert!(state.needs_client_flush(serial, seq, false, true));
    state.panel.dirty = false;

    state.sync.scheduler.queued = true;
    assert!(!state.maintenance_quiet(serial, seq));
    assert!(state.needs_client_flush(serial, seq, false, true));
    state.sync.scheduler.queued = false;

    assert!(!state.maintenance_quiet(serial.wrapping_sub(1), seq));
    assert!(state.needs_client_flush(serial.wrapping_sub(1), seq, false, true));
    assert!(!state.maintenance_quiet(serial, seq.wrapping_sub(1)));
    assert!(state.needs_client_flush(serial, seq.wrapping_sub(1), false, true));
}
